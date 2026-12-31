//! OpenRouter, with the person's own key. The turn is Ollama's
//! (`ollama.rs`): one POST per round, streamed, the tool calls run here
//! through the app (`mcp::dispatch_pub`, which refuses locked notes).
//!
//! The key is typed into Settings › AI and kept in the macOS Keychain, on
//! this Mac only (`keychain::openrouter`), and in this process's memory
//! (`STATE`): never in a file, the settings, a log, an error text or a
//! child's arguments or environment. The Keychain is asked only once
//! OpenRouter is chosen (`load_key`), so nobody else gets macOS's
//! question; if it refuses, the key lasts for this run.
//!
//! Every request goes to `https://openrouter.ai` only, follows no
//! redirect and uses no proxy from the environment.

use learning_skills_requests::Fetch as _;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::Duration;

/// The one host requests go to.
pub const HOST: &str = "openrouter.ai";
const BASE: &str = "https://openrouter.ai/api/v1";

/// The model first in the list (and chosen until another is).
pub const DEFAULT_MODEL: &str = "deepseek/deepseek-v4.1-flash-1214";

/// The short list offered in the model menu and in Settings › AI, by
/// name: OpenRouter's id, and the name shown. Any other id can be typed in
/// Settings. Each was in OpenRouter's public lists on 2026-12-29 with the
/// tools and at least one host that keeps nothing (`/endpoints/zdr`).
pub const MODELS: &[(&str, &str)] = &[
    ("anthropic/claude-haiku-5.5", "Claude Haiku 5.5"),
    ("anthropic/claude-sonnet-5.6", "Claude Sonnet 5.6"),
    ("deepseek/deepseek-v4-pro-0813", "DeepSeek V4 Pro"),
    (DEFAULT_MODEL, "DeepSeek V4.1 Flash"),
    ("google/gemini-3.8-flash", "Gemini 3.8 Flash"),
    ("openai/gpt-6-luna", "GPT-6 Luna"),
    ("mistralai/mistral-large-4-0", "Mistral Large 4"),
];

/// A model's name to show: the short list's, or the id without its maker.
pub fn shown_name(id: &str) -> &str {
    MODELS.iter().find(|m| m.0 == id).map_or_else(|| id.rsplit('/').next().unwrap_or(id), |m| m.1)
}

/// The most tokens one step may write (`max_tokens`), its thinking
/// included; the price limit and the model's own limit may make it less
/// (`step_tokens`).
pub const MAX_TOKENS: u32 = 65_536;

/// The tools that write to a note.
const WRITES: &[&str] = &["create_note", "write_note", "append_to_note", "insert_after_block", "replace_block", "add_svg", crate::web_finds::ADD, "add_page"];

/// Steps that read, in one turn (against a model that reads in a loop):
/// the last of them may not call tools, it answers with what was read.
/// Steps that only write don't count, so a long note written in parts
/// finishes; the price limit is what holds a turn's cost.
const READS: usize = 8;
/// Every step in one turn, whatever it does: a backstop.
const TOTAL: usize = 30;

/// Stop's tooltip, with OpenRouter chosen.
pub fn stop_tip(cx: &gpui::App) -> String {
    match crate::shortcuts::key_of(&crate::app::StopAi, cx) {
        Some(key) => format!("Stop ({key}). What was already sent may still be charged."),
        None => "Stop. What was already sent may still be charged.".to_string(),
    }
}

/// The price limit's small text in Settings › AI.
pub const LIMIT_ABOUT: &str = "An answer stops at about this price. The last step can go over by what it reads.";

// ---- the key ----

/// The person's key. Its `Debug` never shows it.
#[derive(Clone)]
pub struct Key(String);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

/// Where the key stands with the Keychain.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    /// Not asked yet this run.
    Unread,
    Reading,
    /// No key in the Keychain, and none typed.
    Nothing,
    /// Typed; not in the Keychain yet.
    Saving,
    Saved,
    /// The Keychain refused it (why): it lasts for this run.
    ThisRunOnly(String),
    /// One may be there, but macOS didn't let the app read it (why).
    ReadRefused(String),
    /// Removed here; still to go from the Keychain.
    Removing,
    /// The Keychain kept it (why).
    RemoveRefused(String),
}

struct State {
    key: Option<Key>,
    kept: Kept,
}

/// Held only for a moment, never while the Keychain is asked, as the main
/// thread reads it to draw.
static STATE: Mutex<State> = Mutex::new(State { key: None, kept: Kept::Unread });
/// One question to the Keychain at a time.
static ASKING: Mutex<()> = Mutex::new(());

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `typed` as a key: spaces around it are dropped; a key is plain
/// printable ASCII.
fn as_key(typed: &str) -> Result<Key, &'static str> {
    let k = typed.trim();
    if k.is_empty() {
        return Err("Paste your OpenRouter key first.");
    }
    if k.len() > 400 || !k.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("That doesn't look like an OpenRouter key.");
    }
    Ok(Key(k.to_string()))
}

/// `typed` is the key from now on, in memory; `settle_key` puts it in the
/// Keychain.
pub fn set_key(typed: &str) -> Result<(), &'static str> {
    let key = as_key(typed)?;
    *state() = State { key: Some(key), kept: Kept::Saving };
    Ok(())
}

/// Forget the key at once (Remove); `settle_key` takes it out of the
/// Keychain.
pub fn forget_key() {
    *state() = State { key: None, kept: Kept::Removing };
}

/// The key in memory. Never asks the Keychain, so it's safe to draw by.
pub fn key() -> Option<Key> {
    state().key.clone()
}

pub fn kept() -> Kept {
    state().kept.clone()
}

/// The saved key into memory, once a run, when OpenRouter is chosen. May
/// wait for the person's answer to macOS: never on the main thread. A key
/// typed or removed meanwhile wins. Whether it changed anything.
pub fn load_key() -> bool {
    // With a key typed (or removed) there's nothing to read: a turn doesn't
    // wait here for an answer macOS is still owed about saving it.
    if !matches!(kept(), Kept::Unread | Kept::Reading) {
        return false;
    }
    let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(keychain) = crate::keychain::openrouter() else { return false };
    {
        let mut s = state();
        if s.kept != Kept::Unread {
            return false;
        }
        s.kept = Kept::Reading;
    }
    let got = keychain.read();
    let mut s = state();
    if s.kept != Kept::Reading {
        return false;
    }
    *s = match got {
        Ok(None) => State { key: None, kept: Kept::Nothing },
        Ok(Some(k)) => match as_key(&k) {
            Ok(k) => State { key: Some(k), kept: Kept::Saved },
            Err(_) => State { key: None, kept: Kept::ReadRefused("what\u{2019}s saved there isn\u{2019}t a key".into()) },
        },
        Err(why) => State { key: None, kept: Kept::ReadRefused(why) },
    };
    true
}

/// Ask the Keychain again after a refusal (Try Again, Check Again).
pub fn unread_key() {
    let mut s = state();
    if matches!(s.kept, Kept::ReadRefused(_)) {
        s.kept = Kept::Unread;
    }
}

/// The Keychain made to hold what was typed, or nothing after Remove. May
/// wait, as `load_key`. Whatever was typed or removed last is what stays.
/// Whether it changed anything.
pub fn settle_key() -> bool {
    let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(keychain) = crate::keychain::openrouter() else { return false };
    let (key, kept) = {
        let s = state();
        (s.key.clone(), s.kept.clone())
    };
    let now = match (&kept, &key) {
        (Kept::Saving, Some(k)) => keychain.save(&k.0).map_or_else(Kept::ThisRunOnly, |()| Kept::Saved),
        (Kept::Removing, _) => keychain.remove().map_or_else(Kept::RemoveRefused, |()| Kept::Nothing),
        _ => return false,
    };
    let mut s = state();
    // Another key or a Remove since: its own settling is on the way.
    let ours = s.kept == kept && s.key.as_ref().map(|k| &k.0) == key.as_ref().map(|k| &k.0);
    if ours {
        s.kept = now;
    }
    ours
}

/// Tests: as a run starts, nothing asked yet.
#[cfg(test)]
pub(crate) fn as_at_start() {
    *state() = State { key: None, kept: Kept::Unread };
}

/// Where a key is checked: OpenRouter's endpoint for the key in use,
/// `GET /api/v1/key` (https://openrouter.ai/docs/api/reference/limits, read
/// 2026-12-24). It asks no model, so no tokens are spent. Read on the
/// thread asking, as tests point it elsewhere.
pub fn key_check_url() -> String {
    format!("{}/key", base())
}

/// Whether OpenRouter takes `key`: one GET to `url`, never a paid call.
/// What it says never holds the key, and nothing is kept or logged.
pub fn check_key(url: &str, key: &Key) -> Result<(), String> {
    if !allowed(url) {
        return Err("Not OpenRouter's address; nothing was sent.".into());
    }
    match agent().get(url).set("Authorization", &format!("Bearer {}", key.0)).fetch() {
        Ok(r) if (200..300).contains(&r.status()) => Ok(()),
        Ok(r) => Err(format!("OpenRouter answered {}; nothing was checked.", r.status())),
        Err(ureq::Error::Status(401 | 403, _)) => Err("OpenRouter didn\u{2019}t take this key. Check it, or make a new one on openrouter.ai.".into()),
        Err(ureq::Error::Status(code, _)) => Err(format!("OpenRouter answered {code}. Try Check again in a moment.")),
        Err(e) => Err(scrub(&network_words(&e), key)),
    }
}

/// `s` with `key` cut out, should it ever be in it.
fn scrub(s: &str, key: &Key) -> String {
    if key.0.is_empty() { s.to_string() } else { s.replace(&key.0, "…") }
}

// ---- where requests go ----

/// The API's address. Tests point it at a server on this Mac; nothing
/// else can (`test_base` is test code only).
fn base() -> String {
    #[cfg(test)]
    if let Some(b) = test_base::get() {
        return b;
    }
    BASE.to_string()
}

#[cfg(test)]
pub(crate) mod test_base {
    use std::cell::RefCell;
    thread_local! {
        static TEST_BASE: RefCell<Option<String>> = const { RefCell::new(None) };
    }
    pub fn set(b: Option<String>) {
        TEST_BASE.with(|t| *t.borrow_mut() = b);
    }
    pub fn get() -> Option<String> {
        TEST_BASE.with(|t| t.borrow().clone())
    }
}

/// Whether `url` may be asked: https to `openrouter.ai` (in tests, also
/// http to 127.0.0.1).
fn allowed(url: &str) -> bool {
    let ours = url.strip_prefix("https://").is_some_and(|r| r.split('/').next() == Some(HOST));
    #[cfg(test)]
    let ours = ours || url.starts_with("http://127.0.0.1:");
    ours
}

/// No redirect, no proxy from the environment, 120 s; https only outside
/// tests.
fn agent() -> ureq::Agent {
    let b = ureq::AgentBuilder::new().redirects(0).try_proxy_from_env(false).timeout(Duration::from_secs(120));
    #[cfg(not(test))]
    let b = b.https_only(true);
    b.build()
}

/// The longest a step may go without a byte, and the longest one step
/// may take. OpenRouter answers 200 at once and keeps the connection open
/// (with whitespace) while the host writes, so a step with a lot of room
/// and thinking can take minutes: one wait for the whole request cut such
/// a step's answer off (633: "couldn't be read").
const STEP_QUIET: Duration = Duration::from_secs(300);
const STEP_MOST: Duration = Duration::from_secs(20 * 60);

fn step_waits() -> (Duration, Duration) {
    #[cfg(test)]
    if let Some(w) = test_waits::get() {
        return w;
    }
    (STEP_QUIET, STEP_MOST)
}

#[cfg(test)]
pub(crate) mod test_waits {
    use std::cell::Cell;
    use std::time::Duration;
    thread_local! {
        static WAITS: Cell<Option<(Duration, Duration)>> = const { Cell::new(None) };
    }
    pub fn set(w: Option<(Duration, Duration)>) {
        WAITS.with(|t| t.set(w));
    }
    pub fn get() -> Option<(Duration, Duration)> {
        WAITS.with(|t| t.get())
    }
}

/// The agent for a turn's steps: no byte for `step_waits().0` ends a
/// step (ureq's overall timeout would override that one, so the most a
/// step may take is kept by `read_step`).
fn step_agent() -> ureq::Agent {
    let (quiet, _) = step_waits();
    let b = ureq::AgentBuilder::new().redirects(0).try_proxy_from_env(false).timeout_connect(Duration::from_secs(30)).timeout_read(quiet).timeout_write(quiet);
    #[cfg(not(test))]
    let b = b.https_only(true);
    b.build()
}

/// A step's answer, read whole: what went wrong in plain words (its
/// size, never its text, which may hold a note's), else its JSON.
/// `stopped` (Stop pressed) is looked at after each piece that comes:
/// then the connection is dropped at once (an empty error), so OpenRouter
/// can stop writing, and charging.
fn read_step(r: ureq::Response, started: std::time::Instant, stopped: &dyn Fn() -> bool, tx: &async_channel::Sender<Event>) -> Result<(Value, bool), String> {
    if r.content_type() == "text/event-stream" {
        return read_stream(r, started, stopped, tx).map(|v| (v, true));
    }
    read_whole(r, started, stopped).map(|v| (v, false))
}

/// A whole answer (not streamed: an error, or a host that doesn't
/// stream), as `read_step`.
fn read_whole(r: ureq::Response, started: std::time::Instant, stopped: &dyn Fn() -> bool) -> Result<Value, String> {
    let (_, most) = step_waits();
    let status = r.status();
    let mut body = Vec::new();
    use std::io::Read as _;
    let mut reader = r.into_reader().take(32 << 20);
    let mut chunk = [0u8; 16 << 10];
    let failed = loop {
        if stopped() {
            return Err(String::new());
        }
        if started.elapsed() > most {
            return Err(too_long(most));
        }
        match reader.read(&mut chunk) {
            Ok(0) => break None,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => break Some(e),
        }
    };
    if let Some(e) = failed {
        return Err(read_failed(&e, started, body.len()));
    }
    serde_json::from_slice(&body).map_err(|e| {
        if e.is_eof() {
            cut_off(body.len())
        } else {
            format!("OpenRouter's answer wasn't JSON (HTTP {status}, {} bytes). Ask again.", body.len())
        }
    })
}

/// What went wrong reading a step, in words: its size, never its text.
fn read_failed(e: &std::io::Error, started: std::time::Instant, bytes: usize) -> String {
    let (quiet, most) = step_waits();
    let timed_out = matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock);
    if timed_out && started.elapsed() > most {
        too_long(most)
    } else if timed_out {
        format!("OpenRouter sent nothing for {} in the middle of an answer, so the app stopped waiting. Ask again.", minutes(quiet))
    } else {
        cut_off(bytes)
    }
}

fn too_long(most: Duration) -> String {
    format!("One step took longer than {}, so the app stopped waiting. Ask for less at once, or choose a lower Thinking level in Settings \u{2192} AI.", minutes(most))
}

fn cut_off(bytes: usize) -> String {
    format!("OpenRouter's answer was cut off after {bytes} bytes. Ask again.")
}

/// The longest line of a stream, and the longest a tool call's
/// arguments may get (as `local_ai_stream`'s).
const LINE_MOST: usize = 2 << 20;
const ARGS_MOST: usize = 1 << 20;
/// The most tool calls in one step (as `local_ai_stream::MAX_CALLS`).
const CALLS_MOST: usize = 16;

/// A streamed step (`"stream": true`): its text sent as `Event::Text`
/// pieces as they come; the rest put together into the shape of a whole
/// answer, so the turn treats both alike. Stop is looked at after each
/// piece read and each line; then the connection is dropped (an empty
/// error). Errors say what went wrong, never the answer's text.
fn read_stream(r: ureq::Response, started: std::time::Instant, stopped: &dyn Fn() -> bool, tx: &async_channel::Sender<Event>) -> Result<Value, String> {
    let (_, most) = step_waits();
    use std::io::Read as _;
    let mut reader = r.into_reader().take(32 << 20);
    let mut chunk = [0u8; 16 << 10];
    let mut pending: Vec<u8> = Vec::new();
    let mut read = 0;
    let mut s = Stream::default();
    let mut thinks = false;
    let one = |line: &[u8], s: &mut Stream| -> Result<(), String> {
        let line = std::str::from_utf8(line).map_err(|_| "OpenRouter's answer couldn\u{2019}t be read (not text). Ask again.".to_string())?;
        if let Some(t) = s.line(line.trim_end_matches('\r'))? {
            let _ = tx.send_blocking(Event::Text(t));
        }
        Ok(())
    };
    loop {
        if stopped() {
            return Err(String::new());
        }
        if started.elapsed() > most {
            return Err(too_long(most));
        }
        let n = match reader.read(&mut chunk) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(read_failed(&e, started, read)),
        };
        read += n;
        if n == 0 {
            if !pending.is_empty() {
                let rest = std::mem::take(&mut pending);
                one(&rest, &mut s)?;
            }
            break;
        }
        pending.extend_from_slice(&chunk[..n]);
        while let Some(at) = pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = pending.drain(..=at).collect();
            one(&line[..line.len() - 1], &mut s)?;
            if !thinks && (!s.reasoning.is_empty() || !s.details.is_empty()) {
                thinks = true;
                let _ = tx.send_blocking(Event::Thinking);
            }
            if stopped() {
                return Err(String::new());
            }
            if s.ended() {
                return s.answer();
            }
        }
        if pending.len() > LINE_MOST {
            return Err(format!("A line of OpenRouter's answer was longer than {} MB, so the answer stopped. Ask again.", LINE_MOST >> 20));
        }
    }
    if !s.ended() {
        return Err(cut_off(read));
    }
    s.answer()
}

/// One tool call as it came in pieces.
#[derive(Default)]
struct Partial {
    index: u64,
    id: Option<String>,
    name: Option<String>,
    arguments: String,
}

/// A step's stream put together: the rules for its tool calls are
/// `local_ai_stream::Assembler`'s (reviewed), in OpenRouter's words.
#[derive(Default)]
struct Stream {
    text: String,
    reasoning: String,
    details: Vec<Value>,
    calls: Vec<Partial>,
    finish: Option<String>,
    usage: Value,
    /// The host that answered, for the log.
    host: Value,
    error: Option<Value>,
    done: bool,
}

impl Stream {
    /// Over: `[DONE]` or an error came. A finish alone isn't the end:
    /// the usage chunk comes after it, just before `[DONE]`.
    fn ended(&self) -> bool {
        self.done || self.error.is_some()
    }

    /// One line: `Ok(Some(text))` for new text to show.
    fn line(&mut self, line: &str) -> Result<Option<String>, String> {
        // Comments (": OPENROUTER PROCESSING") and other fields: skipped.
        let Some(data) = line.strip_prefix("data:") else { return Ok(None) };
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return Ok(None);
        }
        if data.is_empty() {
            return Ok(None);
        }
        let v: Value = serde_json::from_str(data).map_err(|_| "OpenRouter\u{2019}s answer couldn\u{2019}t be read (a line wasn\u{2019}t JSON). Ask again.".to_string())?;
        if v["usage"].is_object() {
            self.usage = v["usage"].clone();
        }
        if v["provider"].is_string() {
            self.host = v["provider"].clone();
        }
        let choice = &v["choices"][0];
        if let Some(e) = v["error"].as_object().or_else(|| choice["error"].as_object()) {
            self.error = Some(Value::Object(e.clone()));
            return Ok(None);
        }
        if let Some(r) = choice["finish_reason"].as_str().filter(|r| !r.is_empty()) {
            self.finish = Some(r.to_string());
        }
        let delta = &choice["delta"];
        if let Some(r) = delta["reasoning"].as_str() {
            self.reasoning.push_str(r);
        }
        if let Some(d) = delta["reasoning_details"].as_array() {
            for piece in d {
                self.detail(piece);
            }
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for piece in calls {
                self.call(piece)?;
            }
        }
        match delta["content"].as_str().filter(|t| !t.is_empty()) {
            Some(t) => {
                self.text.push_str(t);
                Ok(Some(t.to_string()))
            }
            None => Ok(None),
        }
    }

    /// A piece of the reasoning's details: joined to the last one of the
    /// same index and type, else a new one.
    fn detail(&mut self, piece: &Value) {
        let same = |d: &Value| d["index"] == piece["index"] && d["type"] == piece["type"];
        match self.details.last_mut().filter(|d| same(d)) {
            Some(d) => {
                for (k, v) in piece.as_object().into_iter().flatten() {
                    match (k.as_str(), v.as_str(), d[k].as_str()) {
                        ("text" | "summary" | "data", Some(more), Some(had)) => d[k] = json!(format!("{had}{more}")),
                        _ => d[k] = v.clone(),
                    }
                }
            }
            None => self.details.push(piece.clone()),
        }
    }

    fn call(&mut self, piece: &Value) -> Result<(), String> {
        let Some(index) = piece["index"].as_u64() else {
            return Err("OpenRouter sent a tool call without its number, so the answer stopped. Ask again.".into());
        };
        let at = match self.calls.iter().position(|c| c.index == index) {
            Some(at) => at,
            None => {
                if self.calls.len() >= CALLS_MOST {
                    return Err(format!("The model asked for too many tools at once (more than {CALLS_MOST}), so the answer stopped. Ask again, perhaps about less at once."));
                }
                self.calls.push(Partial { index, ..Partial::default() });
                self.calls.len() - 1
            }
        };
        let p = &mut self.calls[at];
        let twice = || "OpenRouter sent two tool calls with one number, so the answer stopped. Ask again.".to_string();
        if let Some(id) = piece["id"].as_str().filter(|s| !s.is_empty()) {
            match &p.id {
                Some(had) if had != id => return Err(twice()),
                _ => p.id = Some(id.to_string()),
            }
        }
        if let Some(name) = piece["function"]["name"].as_str().filter(|s| !s.is_empty()) {
            match &p.name {
                Some(had) if had != name => return Err(twice()),
                _ => p.name = Some(name.to_string()),
            }
        }
        if let Some(a) = piece["function"]["arguments"].as_str() {
            p.arguments.push_str(a);
            if p.arguments.len() > ARGS_MOST {
                return Err(format!("A tool call from the model was too long (over {} MB), so the answer stopped. Ask for it in parts.", ARGS_MOST >> 20));
            }
        }
        Ok(())
    }

    /// The step as a whole answer's JSON. A call without its id or name
    /// ends the turn; nothing of it is run.
    fn answer(self) -> Result<Value, String> {
        if let Some(e) = self.error {
            return Ok(json!({ "error": e, "usage": self.usage }));
        }
        let mut calls = Vec::new();
        for p in self.calls {
            let (Some(id), Some(name)) = (p.id, p.name) else {
                return Err("OpenRouter sent a tool call without its name or id, so the answer stopped. Ask again.".into());
            };
            let arguments = if p.arguments.trim().is_empty() { "{}".to_string() } else { p.arguments };
            calls.push(json!({ "id": id, "type": "function", "function": { "name": name, "arguments": arguments } }));
        }
        let mut message = json!({ "role": "assistant", "content": if self.text.is_empty() { Value::Null } else { json!(self.text) } });
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        if !self.reasoning.is_empty() {
            message["reasoning"] = json!(self.reasoning);
        }
        if !self.details.is_empty() {
            message["reasoning_details"] = json!(self.details);
        }
        Ok(json!({ "choices": [{ "message": message, "finish_reason": self.finish }], "usage": self.usage, "provider": self.host }))
    }
}

/// A wait in words: "5 minutes", "20 minutes", "0.2 seconds".
fn minutes(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s >= 60. {
        let m = (s / 60.).round() as u64;
        format!("{m} minute{}", if m == 1 { "" } else { "s" })
    } else {
        format!("{} seconds", (s * 10.).round() / 10.)
    }
}

// ---- the public models list (no key) ----

/// How far over the public list's price the price reckoned with may be. A
/// host may ask twice that price: 20 times the public one at the very most.
const FAR: f64 = 10.;

/// A model as the public list has it: prices in dollars per token.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub prompt: f64,
    pub completion: f64,
    /// What the hosts that keep nothing usually ask (`typical`), if known.
    pub host_price: Option<(f64, f64)>,
    pub tools: bool,
    /// The most it writes in one step (`top_provider.max_completion_tokens`).
    pub max_out: Option<u32>,
    /// Whether it thinks, and takes a thinking level.
    pub thinks: bool,
    /// Its thinking can't be switched off (`reasoning.mandatory`).
    pub always_thinks: bool,
}

impl Model {
    /// The price to reckon with, for reading and for writing: the hosts'
    /// usual one, but never over `FAR` times the public list's, so a few
    /// very dear hosts can't set it. The public list's own can be one cheap
    /// host's that isn't among ours: then no host of ours was within twice
    /// it, and nothing could be asked (DeepSeek V4.1 Flash, 2026-12-29).
    pub fn price(&self) -> (f64, f64) {
        self.host_price.map_or((self.prompt, self.completion), |(p, c)| (p.min(FAR * self.prompt), c.min(FAR * self.completion)))
    }

    /// Its name without the maker: "DeepSeek V4.1 Flash 1214".
    pub fn short_name(&self) -> String {
        self.name.split_once(": ").map_or(self.name.as_str(), |(_, n)| n).to_string()
    }
}

/// The models in OpenRouter's public list
/// (https://openrouter.ai/docs/api-reference/list-available-models):
/// `pricing.prompt` and `pricing.completion` are dollars per token, as
/// strings; `supported_parameters` lists "tools" for a model that can
/// use them. Asked without the key.
pub fn models() -> Result<Vec<Model>, String> {
    let url = format!("{}/models", base());
    if !allowed(&url) {
        return Err("not OpenRouter's address".into());
    }
    let r = agent().get(&url).fetch().map_err(|e| network_words(&e))?;
    if !(200..300).contains(&r.status()) {
        return Err(format!("OpenRouter's model list answered {}.", r.status()));
    }
    let v: Value = r.into_json().map_err(|_| "OpenRouter's model list couldn't be read.".to_string())?;
    let mut list = parse_models(&v);
    // Without it, the public list's prices are used.
    if let Ok(hosts) = hosts() {
        for m in &mut list {
            m.host_price = typical(&hosts, &m.id);
        }
    }
    Ok(list)
}

/// The hosts that keep nothing, from OpenRouter's public list
/// (https://openrouter.ai/docs/api-reference/endpoints/list-endpoints-zdr).
/// Asked without the key.
fn hosts() -> Result<Value, String> {
    let r = agent().get(&format!("{}/endpoints/zdr", base())).timeout(Duration::from_secs(15)).fetch().map_err(|e| network_words(&e))?;
    if !(200..300).contains(&r.status()) {
        return Err(format!("OpenRouter's host list answered {}.", r.status()));
    }
    r.into_json().map_err(|_| "OpenRouter's host list couldn't be read.".to_string())
}

/// The middle price (of two, the lower) of the hosts in `v` that run `id`
/// with the tools, at their normal speed (not a dearer fast lane or a
/// cheaper slow one).
fn typical(v: &Value, id: &str) -> Option<(f64, f64)> {
    let has = |h: &Value, what: &str| h["supported_parameters"].as_array().is_some_and(|p| p.iter().any(|x| x == what));
    let price = |h: &Value, k: &str| h["pricing"][k].as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| h["pricing"][k].as_f64()).filter(|p| p.is_finite() && *p >= 0.);
    let (mut reads, mut writes): (Vec<f64>, Vec<f64>) = v["data"]
        .as_array()?
        .iter()
        .filter(|h| h["model_id"] == id && h["service_tier"].is_null() && has(h, "tools") && has(h, "max_tokens"))
        .filter_map(|h| Some((price(h, "prompt")?, price(h, "completion")?)))
        .unzip();
    let middle = |l: &mut Vec<f64>| {
        l.sort_by(f64::total_cmp);
        l.get(l.len().saturating_sub(1) / 2).copied()
    };
    Some((middle(&mut reads)?, middle(&mut writes)?))
}

fn parse_models(v: &Value) -> Vec<Model> {
    let price = |m: &Value, k: &str| m["pricing"][k].as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| m["pricing"][k].as_f64());
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(Model {
                id: m["id"].as_str()?.to_string(),
                name: m["name"].as_str().unwrap_or_else(|| m["id"].as_str().unwrap_or("")).to_string(),
                prompt: price(m, "prompt")?,
                completion: price(m, "completion")?,
                host_price: None,
                tools: m["supported_parameters"].as_array().is_some_and(|p| p.iter().any(|x| x == "tools")),
                always_thinks: m["reasoning"]["mandatory"] == true,
                thinks: m["supported_parameters"].as_array().is_some_and(|p| p.iter().any(|x| x == "reasoning" || x == "reasoning_effort")),
                max_out: m["top_provider"]["max_completion_tokens"].as_u64().map(|n| n.min(u32::MAX as u64) as u32).filter(|n| *n > 0),
            })
        })
        .collect()
}

/// The public list, read once a run (`model_info`).
static LIST: Mutex<Vec<Model>> = Mutex::new(Vec::new());

/// `id` in the public list (`None`: it isn't in it), read from OpenRouter
/// if it isn't yet (never on the main thread: it may wait for the network).
/// An error: the list couldn't be read.
// The chat fakes its turns in tests: not called there.
#[cfg_attr(test, allow(dead_code))]
pub fn model_info(id: &str) -> Result<Option<Model>, String> {
    let find = |l: &[Model]| l.iter().find(|m| m.id == id).cloned();
    if let Some(m) = find(&LIST.lock().unwrap_or_else(|e| e.into_inner())) {
        return Ok(Some(m));
    }
    let got = models()?;
    if got.is_empty() {
        return Err("OpenRouter\u{2019}s list of models came back empty".into());
    }
    let m = find(&got);
    // Kept only with the hosts' prices: without them it's read again for the
    // next question, not wrong until the app is started again.
    if got.iter().any(|m| m.host_price.is_some()) {
        *LIST.lock().unwrap_or_else(|e| e.into_inner()) = got;
    }
    Ok(m)
}

/// `id` in the list as already read, never asking OpenRouter: for the
/// main thread (Settings).
pub fn known_model(id: &str) -> Option<Model> {
    LIST.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|m| m.id == id).cloned()
}

/// Whether a question with a long note open may well stop early at
/// `limit` (dollars): two steps that each read `LONG_READ` tokens (the
/// note, the rules and the tools) and write 1,000 would cost more.
pub fn stops_early((reads, writes): (f64, f64), limit: f64) -> bool {
    2. * (LONG_READ * reads + 1000. * writes) > limit
}

const LONG_READ: f64 = 20_000.;

/// The thinking levels offered: what's saved, its words, its id.
pub const THINKING: &[(&str, &str, &str)] = &[("", "Model's own", "openrouter-thinking-own"), ("high", "High", "openrouter-thinking-high"), ("low", "Low", "openrouter-thinking-low"), ("none", "Off", "openrouter-thinking-off")];

/// "Cheapest host"'s small text.
pub const CHEAPEST_ABOUT: &str = "Some of the cheapest hosts run a reduced version of the model, which can answer less well.";

/// The `Ask` for `id`, its prices and name from the public list.
// The chat fakes its turns in tests: not called there.
#[cfg_attr(test, allow(dead_code))]
pub fn ask_for(id: &str, limit: f64) -> Ask {
    let found = model_info(id);
    // The list has no `:nitro` and the like, which OpenRouter still takes.
    let gone = matches!(found, Ok(None)) && !id.contains(':');
    let info = found.ok().flatten();
    Ask {
        model: id.to_string(),
        name: info.as_ref().map_or_else(|| id.rsplit('/').next().unwrap_or(id).to_string(), Model::short_name),
        tools: info.as_ref().map(|m| m.tools),
        list_price: info.as_ref().map(Model::price),
        max_out: info.as_ref().and_then(|m| m.max_out),
        thinks: info.as_ref().map(|m| m.thinks),
        always_thinks: info.as_ref().is_some_and(|m| m.always_thinks),
        gone,
        effort: None,
        cheapest: false,
        limit,
        made: Vec::new(),
        purse: None,
    }
}

// ---- a turn ----

/// What one turn cost, from what OpenRouter reported.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spent {
    /// The model's name, for the cost line's tooltip.
    pub model: String,
    /// Dollars. `None` if a round came back without a cost.
    pub cost: Option<f64>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// A step was sent and its price never came.
    pub unknown: bool,
}

impl Spent {
    fn add(&mut self, usage: &Value, first: bool) {
        // `usage.cost` is in every answer
        // (https://openrouter.ai/docs/use-cases/usage-accounting), in
        // credits; a credit is a dollar.
        let c = usage["cost"].as_f64();
        self.cost = match (first, self.cost, c) {
            (true, _, c) => c,
            (false, Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
        self.tokens_in += usage["prompt_tokens"].as_u64().unwrap_or(0);
        self.tokens_out += usage["completion_tokens"].as_u64().unwrap_or(0);
    }

    /// What it cost so far, for an error: "$0.0012", or the tokens when no
    /// cost came.
    pub fn shown(&self) -> String {
        match self.cost {
            Some(c) => dollars(c),
            None => format!("{} tokens in, {} out (no cost reported)", self.tokens_in, self.tokens_out),
        }
    }
}

/// "$0.0012": four decimals under a cent, two above.
pub fn dollars(c: f64) -> String {
    if c < 0.01 { format!("${c:.4}") } else { format!("${c:.2}") }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Text(String),
    /// A tool call: its name and arguments.
    ToolCall(String, Value),
    /// The last tool call failed (its ✕); its error went back to the
    /// model in words.
    ToolFailed,
    /// It has begun to think: nothing to show yet.
    Thinking,
    Error(String),
    /// What the turn did to notes, in words for the next turn (`Changed`
    /// before `Done`, only when it changed some).
    Changed(String),
    /// A note it made (id, title), for the chat's list (`Ask::made`).
    Made(u64, String),
    /// The turn is over; what it cost.
    Done(Spent),
}

/// What the turn needs besides the messages.
#[derive(Debug, Clone)]
pub struct Ask {
    pub model: String,
    /// Its name for the cost line's tooltip ("DeepSeek V4.1 Flash 1214").
    pub name: String,
    /// Whether the public list says it can use tools (`None`: unknown).
    pub tools: Option<bool>,
    /// The model's usual prices (`Model::price`, dollars per token), if
    /// known: the most an endpoint may charge is twice these.
    pub list_price: Option<(f64, f64)>,
    /// The most the model writes in one step, if the list says.
    pub max_out: Option<u32>,
    /// Whether the list says it thinks (`None`: unknown).
    pub thinks: Option<bool>,
    /// The list says its thinking can't be switched off.
    pub always_thinks: bool,
    /// The list was read just now, and the model isn't in it.
    pub gone: bool,
    /// The thinking level chosen ("high", "low", "none"); `None`: the
    /// model's own, nothing sent.
    pub effort: Option<String>,
    /// "Cheapest host": OpenRouter sorts the allowed hosts by price.
    pub cheapest: bool,
    /// The highest price per question, in dollars.
    pub limit: f64,
    /// The notes this chat made (id, title): one is never made twice.
    pub made: Vec<(u64, String)>,
    /// A question asked in Live: the session it's paid from.
    pub purse: Option<std::sync::Arc<crate::live_paid::Purse>>,
}

/// The most tokens `body` can be, reckoned before it's sent: three bytes
/// each, where ordinary text has about four.
fn most_tokens(body: &Value) -> f64 {
    (body.to_string().len() as f64 / 3.).ceil()
}

/// The rules' last words: how much one step can write.
pub(crate) fn room_rule(tokens: &str) -> String {
    format!(
        "\n\nEach of your steps can write about {tokens} tokens, your thinking included. Write a long note in parts: create it with its first part, then add one section per step with append_to_note, and each figure with add_svg in its own step."
    )
}

/// The tools in OpenAI's form; `view_image` isn't one (text only).
fn tools() -> Vec<Value> {
    crate::mcp::tool_specs_pub()
        .into_iter()
        .map(|spec| {
            json!({
                "type": "function",
                "function": { "name": spec["name"], "description": spec["description"], "parameters": spec["inputSchema"] }
            })
        })
        .collect()
}

/// One request's body. Always with the privacy switches: only endpoints
/// that keep nothing (`zdr`) and collect nothing (`data_collection`),
/// that can use the tools (`require_parameters`), and none dearer than
/// twice the usual price (`max_price`, dollars per million tokens); see
/// https://openrouter.ai/docs/features/provider-routing.
/// What a step may write: at most `MAX_TOKENS`, and at most what's left
/// of the limit after `spent` at twice the usual price (`max_price`'s
/// cap), so even a dear model's first step keeps near the limit; at
/// least 256, so it can still say something.
fn step_tokens(ask: &Ask, spent: f64) -> (u32, Cap) {
    let mut n = (MAX_TOKENS, Cap::Most);
    if let Some((_, out)) = ask.list_price.filter(|(_, o)| *o > 0.) {
        let left = ((ask.limit - spent).max(0.) / (2. * out)).floor();
        if left < n.0 as f64 {
            n = ((left as u32).max(256), Cap::Limit);
        }
    }
    if let Some(m) = ask.max_out.filter(|m| *m < n.0) {
        n = (m, Cap::Model);
    }
    // One that may think long gets half, so there's room left to ask again
    // without thinking (`less_thinking`): DeepSeek V4.1 Flash used 62,500
    // tokens and had no answer (2026-12-30).
    let half = (n.0 / 2).max(THINKS_IN);
    if ask.thinks == Some(true) && !matches!(level(ask), Some("low" | "none")) && half < n.0 {
        n = (half, Cap::Thinks);
    }
    n
}

/// A step that may think long has at least this much room, if the limit
/// and the model give it.
const THINKS_IN: u32 = 16_000;

/// Less room than this isn't worth asking again in.
const AGAIN_IN: u32 = 4_000;

/// The thinking level that counts: Off does nothing for a model that
/// always thinks (`body` sends none), so it thinks at its own.
fn level(ask: &Ask) -> Option<&str> {
    ask.effort.as_deref().filter(|e| *e != "none" || !ask.always_thinks)
}

/// The level that makes `ask` think less than it does now, to ask again
/// with; `None`: it can't think less, or isn't known to think.
fn less_thinking(ask: &Ask) -> Option<&'static str> {
    if ask.thinks != Some(true) {
        return None;
    }
    match level(ask) {
        Some("none") => None,
        Some("low") => (!ask.always_thinks).then_some("none"),
        _ => Some(if ask.always_thinks { "low" } else { "none" }),
    }
}

/// Out of room with no answer, and not asked again, or in vain. The limit
/// is named only where a higher one gives clearly more room.
/// `short`: too little of it was left to ask again.
fn no_answer_words(ask: &Ask, spent: &Spent, short: bool) -> String {
    let cost = spent.cost.map(|_| format!(", and {COST}{}", spent.shown())).unwrap_or_default();
    let short = if short { SHORT } else { "" };
    // The room a new question would start with.
    let (n, cap) = step_tokens(&Ask { thinks: Some(false), ..ask.clone() }, 0.);
    let limit = if cap == Cap::Limit && n < MAX_TOKENS / 2 { ", raise your price limit in Settings \u{2192} AI," } else { "," };
    format!("{} ran out of room before it got to an answer{cost}{short}. Ask for a smaller part first{limit} or choose another model.", ask.name)
}

/// The app's own words to a model whose answer was cut off.
const GO_ON: &str = "[Your answer was cut off there. Go on from exactly where it stopped; don't repeat anything, and don't mention this.]";

const COST: &str = "that cost ";
const SHORT: &str = "; too little of your price limit was left to try again";

/// A step that failed, in numbers for the app's own log: never a word of
/// the chat, a note or the answer.
fn failed_step(ask: &Ask, answer: &Value, room: u32, started: std::time::Instant) -> String {
    // From the network: only plain short names.
    let plain = |v: &Value| v.as_str().map_or_else(|| "?".into(), |s| s.chars().filter(|c| c.is_ascii_alphanumeric() || " -_./".contains(*c)).take(40).collect::<String>());
    let n = |v: &Value| v.as_u64().map_or_else(|| "?".into(), |n| n.to_string());
    let u = &answer["usage"];
    format!(
        "model={} host={} finish={} thinking={} room={room} in={} out={} thought={} cost={} seconds={}",
        plain(&json!(ask.model)),
        plain(&answer["provider"]),
        plain(&answer["choices"][0]["finish_reason"]),
        plain(&json!(ask.effort.as_deref().unwrap_or("own"))),
        n(&u["prompt_tokens"]),
        n(&u["completion_tokens"]),
        n(&u["completion_tokens_details"]["reasoning_tokens"]),
        u["cost"].as_f64().map_or_else(|| "?".into(), |c| format!("{c:.6}")),
        started.elapsed().as_secs()
    )
}

/// The app's own log of failed steps, beside the library: on this Mac
/// only, never synced, its last `LOG_LINES`.
const LOG: &str = "openrouter.log";
const LOG_LINES: usize = 200;

fn log_failed(line: &str) {
    #[cfg(test)]
    if !crate::persistence::has_test_dir() {
        return;
    }
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let path = crate::persistence::app_dir().join(LOG);
    let had = std::fs::read_to_string(&path).unwrap_or_default();
    let had: Vec<&str> = had.lines().collect();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut all = had[had.len().saturating_sub(LOG_LINES - 1)..].join("\n");
    if !all.is_empty() {
        all.push('\n');
    }
    all.push_str(&format!("{at} {line}\n"));
    // Not worth a word to the person if it can't be written.
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&path) {
        let _ = f.write_all(all.as_bytes());
    }
}

/// What set a step's tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cap {
    Most,
    Limit,
    Model,
    /// Half of it, as it may think long.
    Thinks,
    /// What's left of the Live session's limit.
    Live,
}

/// 41666 as "41,666".
fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The room a step had, in words, and what set it.
fn room_words(ask: &Ask, (n, cap): (u32, Cap)) -> String {
    let n = thousands(n);
    match cap {
        Cap::Most => format!("its {n} tokens, the most for one step"),
        Cap::Limit => format!("its {n} tokens for one step, set by your {} limit; you can raise it in Settings \u{2192} AI", dollars(ask.limit)),
        Cap::Model => format!("its {n} tokens, the most this model writes in one step"),
        Cap::Thinks => format!("its {n} tokens for one step, its thinking included"),
        Cap::Live => "it had to be short to stay within the Live session\u{2019}s price limit".into(),
    }
}

/// `last`: the turn's last request, which must answer in words. `spent`:
/// what the turn has cost so far.
pub(crate) fn body(ask: &Ask, messages: &[Value], tools: &[Value], last: bool, spent: f64) -> Value {
    let mut provider = json!({ "zdr": true, "data_collection": "deny", "require_parameters": true });
    if ask.cheapest {
        provider["sort"] = json!("price");
    }
    if let Some((p, c)) = ask.list_price {
        provider["max_price"] = json!({ "prompt": p * 2e6, "completion": c * 2e6 });
    }
    let mut b = json!({
        "model": ask.model,
        "messages": messages,
        "tools": tools,
        "max_tokens": step_tokens(ask, spent).0,
        "provider": provider,
        // Pieces as they're written: a slow step is seen to be working,
        // and Stop closes it within a line.
        "stream": true,
    });
    // Every tool switched off (`ai_tools`): an empty list is refused.
    if tools.is_empty() {
        b.as_object_mut().expect("an object").remove("tools");
    } else if last {
        b["tool_choice"] = json!("none");
    }
    // Only to a model the list says thinks, and only a level it knows.
    if let Some(e) = ask.effort.as_deref().filter(|e| ["high", "low", "none"].contains(e)).filter(|_| ask.thinks == Some(true)).filter(|e| *e != "none" || !ask.always_thinks) {
        b["reasoning"] = json!({ "effort": e });
    }
    b
}

/// An answer's words: a string, or (some hosts) a list of text parts.
fn words_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect(),
        _ => String::new(),
    }
}

/// One turn: `messages` (the system prompt, the chat since its cut, and
/// the new message) sent, the tools it asks for run, until it answers in
/// words. Stopped (`tx` closed): no further request, no further tool.
// The chat fakes its turns in tests: not called there.
#[cfg_attr(test, allow(dead_code))]
pub fn run_turn(messages: Vec<Value>, ask: &Ask, tx: &async_channel::Sender<Event>) {
    run_turn_with(messages, ask, tx, &crate::mcp::dispatch_pub)
}

/// `run_turn`, its tools run by `dispatch` (tests: a stand-in).
pub(crate) fn run_turn_with(mut messages: Vec<Value>, ask: &Ask, tx: &async_channel::Sender<Event>, dispatch: &dyn Fn(&str, &Value) -> Result<String, String>) {
    // Already read when OpenRouter was chosen, unless this came first.
    load_key();
    let Some(key) = key() else {
        let said = match kept() {
            Kept::ReadRefused(_) => "The Mac\u{2019}s Keychain didn\u{2019}t let Limaci read your saved OpenRouter key. Try again in Settings \u{2192} AI, or paste a key there.",
            _ => "Add your OpenRouter key in Settings \u{2192} AI first.",
        };
        let _ = tx.send_blocking(Event::Error(said.into()));
        let _ = tx.send_blocking(Event::Done(Spent::default()));
        return;
    };
    let url = format!("{}/chat/completions", base());
    let mut spent = Spent { model: ask.name.clone(), ..Spent::default() };
    // A turn that stops in words says what it cost so far: there's no
    // reply for the cost line to stand under.
    // What it did to notes, said at the end, whatever ends it.
    let notes = std::cell::RefCell::new(Changed::default());
    let end = |tx: &async_channel::Sender<Event>, spent: &Spent, err: Option<String>| {
        if let Some(said) = notes.borrow().words() {
            let _ = tx.send_blocking(Event::Changed(said));
        }
        if let Some(e) = err {
            let said = e.contains(&format!("{COST}{}", spent.shown()));
            let so_far = if !said && (spent.tokens_in + spent.tokens_out > 0 || spent.cost.is_some()) { format!(" So far: {}.", spent.shown()) } else { String::new() };
            let _ = tx.send_blocking(Event::Error(scrub(&format!("{e}{so_far}"), &key)));
        }
        let _ = tx.send_blocking(Event::Done(spent.clone()));
    };
    if !allowed(&url) {
        return end(tx, &spent, Some("Not OpenRouter's address; nothing was sent.".into()));
    }
    // The price cap is always in the body: without the price, nothing goes.
    if ask.list_price.is_none() {
        if ask.gone {
            return end(tx, &spent, Some(gone_words(&ask.name)));
        }
        return end(tx, &spent, Some("OpenRouter's price for this model couldn't be read, so nothing was sent.".into()));
    }
    if ask.tools == Some(false) {
        return end(tx, &spent, Some(format!("{} can't use tools, which the app needs. Choose another model in Settings \u{2192} AI.", ask.name)));
    }
    let tools = tools();
    let offered: Vec<String> = tools.iter().filter_map(|t| t["function"]["name"].as_str().map(str::to_string)).collect();
    let agent = step_agent();
    // How much room a step has, so a long note comes in parts.
    if let Some(Value::String(system)) = messages.first_mut().filter(|m| m["role"] == "system").map(|m| &mut m["content"]) {
        system.push_str(&room_rule(&thousands(step_tokens(ask, 0.).0)));
    }
    // Whether a step wrote to a note: a stop then leaves it unfinished.
    let mut wrote = false;
    let at_the_cap = |wrote: bool, steps: usize| {
        if wrote {
            format!("It stopped after {steps} steps, the most for one answer, with a note unfinished. Ask it to go on with that note, by its title.")
        } else {
            format!("It stopped after {steps} steps, the most for one answer, before it answered. Ask again, perhaps about less at once.")
        }
    };
    // Steps that read so far (`READS`).
    let mut reads = 0;
    // The chat's notes and this turn's: one title, one note.
    let mut made = ask.made.clone();
    // What it's asked with: without thinking once it ran out of room.
    let mut ask = ask.clone();
    let mut again = false;
    // Whether part of its answer was shown, and it was asked to go on.
    let mut going_on = false;
    // For the step asked again: what reading it all again may cost.
    let mut reading = 0.;
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    for round in 0..TOTAL {
        let last = reads == READS - 1 || round == TOTAL - 1;
        let ask = &mut ask;
        let went_on = std::mem::take(&mut going_on);
        let reckoned = spent.cost.unwrap_or(0.) + std::mem::take(&mut reading);
        let mut room = step_tokens(ask, reckoned);
        if tx.is_closed() {
            return;
        }
        if round > 0 {
            match spent.cost {
                Some(c) if c >= ask.limit => {
                    let e = format!("This answer reached your price limit ({}), so it stopped before the next step.", dollars(ask.limit));
                    return end(tx, &spent, Some(e));
                }
                Some(_) => {}
                // Not known: the limit can't be kept past this step.
                None => return end(tx, &spent, Some("OpenRouter didn't say what this step cost, so the answer stopped here to keep to your limit.".into())),
            }
        }
        let mut asked = body(ask, &messages, &tools, last, reckoned);
        // In Live: only what fits in the session's limit, at the dearest a
        // host may ask (`max_price`). Dropped on the way out, it counts in
        // full.
        let mut hold = None;
        if let Some(purse) = &ask.purse {
            let (reads, writes) = ask.list_price.unwrap_or_default();
            let Some((fits, held)) = purse.hold(most_tokens(&asked) * 2. * reads, 2. * writes, room.0) else {
                return end(tx, &spent, Some(crate::live_paid::NOT_ANSWERED.into()));
            };
            if fits < room.0 {
                room = (fits, Cap::Live);
                asked["max_tokens"] = json!(fits);
            }
            hold = Some(held);
        }
        let mut paid = |dollars: f64| {
            if let Some(h) = hold.take() {
                h.paid(dollars);
            }
        };
        let started = std::time::Instant::now();
        let r = agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", key.0))
            .set("X-Title", "Limaci")
            .fetch_json(asked);
        let (answer, shown): (Value, bool) = match r {
            Ok(r) if (300..400).contains(&r.status()) => {
                paid(0.);
                return end(tx, &spent, Some(format!("OpenRouter sent the request elsewhere ({}); it wasn't followed.", r.status())));
            }
            Ok(r) => match read_step(r, started, &|| tx.is_closed(), tx) {
                Ok(v) => v,
                // Stopped: nothing more, said or sent.
                Err(_) if tx.is_closed() => return,
                Err(e) => {
                    spent.unknown = true;
                    return end(tx, &spent, Some(e));
                }
            },
            Err(ureq::Error::Status(code, r)) => {
                // Refused, so nothing was written. (Their own errors may
                // come after a host began.)
                if code < 500 {
                    paid(0.);
                }
                spent.unknown |= code >= 500;
                let said = r.into_json::<Value>().ok().and_then(|v| v["error"]["message"].as_str().map(str::to_string)).unwrap_or_default();
                return end(tx, &spent, Some(error_words(code, &said, ask)));
            }
            Err(e) => {
                if matches!(e.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed) {
                    paid(0.);
                } else {
                    spent.unknown = true;
                }
                return end(tx, &spent, Some(network_words(&e)));
            }
        };
        // Before a stop is looked at: this step is paid for.
        if let Some(cost) = answer["usage"]["cost"].as_f64() {
            paid(cost);
        }
        if tx.is_closed() {
            return;
        }
        spent.add(&answer["usage"], round == 0);
        let message = answer["choices"][0]["message"].clone();
        let calls = message["tool_calls"].as_array().cloned().unwrap_or_default();
        let cut = answer["choices"][0]["finish_reason"] == "length";
        let wordless = words_of(&message["content"]).trim().is_empty();
        if cut || (calls.is_empty() && wordless) {
            log_failed(&failed_step(ask, &answer, room.0, started));
        }
        // An error after the answer began comes back as 200.
        if let Some(e) = answer["error"].as_object().or_else(|| answer["choices"][0]["error"].as_object()) {
            let code = e.get("code").and_then(Value::as_u64).unwrap_or(500) as u16;
            let said = e.get("message").and_then(Value::as_str).unwrap_or("");
            return end(tx, &spent, Some(error_words(code, said, ask)));
        }
        // Out of room while it thought, or in the middle of a call (which is
        // never run): asked once more without thinking, within the same
        // limit, and so for the rest of the turn.
        let mut short = false;
        if cut
            && !again
            && round + 1 < TOTAL
            && (!calls.is_empty() || wordless)
            && let (Some(less), Some(cost)) = (less_thinking(ask), spent.cost)
        {
            let now = Ask { effort: Some(less.into()), ..ask.clone() };
            // At the dearest a host may ask, as the room is reckoned.
            let read = answer["usage"]["prompt_tokens"].as_u64().unwrap_or(0) as f64 * 2. * ask.list_price.map_or(0., |p| p.0);
            if cost + read < ask.limit && step_tokens(&now, cost + read).0 >= AGAIN_IN {
                // Its words before the call are shown already.
                if shown && !wordless {
                    let _ = tx.send_blocking(Event::Text("\n\n".into()));
                }
                *ask = now;
                again = true;
                reading = read;
                continue;
            }
            short = step_tokens(&now, cost + read).1 == Cap::Limit;
        }
        if cut && !calls.is_empty() {
            // Its last call is cut off: none is run, nor tried again.
            return end(tx, &spent, Some(format!("{} ran out of room while writing to a note ({}); nothing was changed{}. Ask for it in parts.", ask.name, room_words(ask, room), if short { SHORT } else { "" })));
        }
        if calls.is_empty() {
            let words = words_of(&message["content"]);
            if wordless {
                // Never a silent end.
                let e = if went_on {
                    format!("{} didn\u{2019}t go on with its answer, so the end is missing.", ask.name)
                } else if cut {
                    no_answer_words(ask, &spent, short)
                } else if last {
                    at_the_cap(wrote, round + 1)
                } else {
                    format!("{} ended without an answer. Ask again, perhaps in other words.", ask.name)
                };
                return end(tx, &spent, Some(e));
            }
            // Streamed: already shown, piece by piece.
            if !shown {
                let _ = tx.send_blocking(Event::Text(words.clone()));
            }
            // Cut at the half it had: it goes on in the other half, once,
            // with no more thinking than it needs.
            if room.1 == Cap::Thinks
                && cut
                && !again
                && round + 1 < TOTAL
                && let (Some(less), Some(cost)) = (less_thinking(ask), spent.cost)
            {
                let now = Ask { effort: Some(less.into()), ..ask.clone() };
                let u = |k: &str| answer["usage"][k].as_u64().unwrap_or(0) as f64;
                let read = (u("prompt_tokens") + u("completion_tokens")) * 2. * ask.list_price.map_or(0., |p| p.0);
                if cost + read < ask.limit && step_tokens(&now, cost + read).0 >= AGAIN_IN {
                    messages.push(json!({ "role": "assistant", "content": words }));
                    messages.push(json!({ "role": "user", "content": GO_ON }));
                    *ask = now;
                    (again, going_on, reading) = (true, true, read);
                    continue;
                }
            }
            let e = cut.then(|| format!("It was cut off here: {} ran out of room ({}).", ask.name, room_words(ask, room)));
            return end(tx, &spent, e);
        }
        if last {
            // Asked to answer, it still wants tools: none run.
            let e = if wrote { at_the_cap(true, round + 1) } else { format!("{} kept asking to read more after {} steps, so it stopped without an answer. Ask again, perhaps about less at once.", ask.name, round) };
            return end(tx, &spent, Some(e));
        }
        // A reasoning model's reasoning goes back with its calls
        // (https://openrouter.ai/docs/use-cases/reasoning-tokens), so it
        // goes on from where it was.
        let mut back = json!({ "role": "assistant", "content": message["content"], "tool_calls": calls });
        for k in ["reasoning", "reasoning_details"] {
            if !message[k].is_null() {
                back[k] = message[k].clone();
            }
        }
        messages.push(back);
        if calls.iter().any(|c| !WRITES.contains(&c["function"]["name"].as_str().unwrap_or(""))) {
            reads += 1;
        }
        for call in calls {
            if tx.is_closed() {
                return;
            }
            let name = call["function"]["name"].as_str().unwrap_or("").to_string();
            let id = call["id"].clone();
            // A string of JSON, as OpenAI has it; some hosts send the object.
            let args = match &call["function"]["arguments"] {
                Value::String(s) => serde_json::from_str::<Value>(s).ok(),
                v @ Value::Object(_) => Some(v.clone()),
                _ => None,
            };
            let twice = (name == "create_note").then(|| args.as_ref().and_then(|a| a["title"].as_str())).flatten().and_then(|t| made.iter().find(|(_, m)| same(m, t)));
            let result = match args {
                // Only what was offered is ever run.
                _ if !offered.contains(&name) => format!("FAILED, nothing was done: there's no tool called {name}"),
                Some(_) if twice.is_some() => {
                    // No step line for it (no ToolCall), so none to mark.
                    let (id, t) = twice.unwrap();
                    format!("FAILED, nothing was done: you already made note {id} \u{201C}{}\u{201D} in this chat. Add to it with append_to_note (id_or_slug \"id:{id}\") instead of making another.", short_title(t))
                }
                Some(args) => {
                    wrote |= WRITES.contains(&name.as_str());
                    let _ = tx.send_blocking(Event::ToolCall(name.clone(), args.clone()));
                    match dispatch(&name, &args) {
                        Ok(r) => {
                            notes.borrow_mut().note(&name, &args, &r);
                            if name == "create_note"
                                && let (Some(id), Some(t)) = (serde_json::from_str::<Value>(&r).ok().and_then(|v| v["id"].as_u64()), args["title"].as_str())
                            {
                                // In full, for the check; cut only where it's said.
                                made.push((id, t.trim().to_string()));
                                let _ = tx.send_blocking(Event::Made(id, t.trim().to_string()));
                            }
                            r
                        }
                        // Plainly a failure: the model mustn't take it for done.
                        Err(e) => {
                            let _ = tx.send_blocking(Event::ToolFailed);
                            format!("FAILED, nothing was done: {e}")
                        }
                    }
                }
                _ => "FAILED, nothing was done: the arguments weren't JSON".to_string(),
            };
            messages.push(json!({ "role": "tool", "tool_call_id": id, "content": result }));
        }
    }
    end(tx, &spent, Some("Too many steps in one answer; it stopped.".into()))
}

/// A title the AI wrote, as the app repeats it in later turns: trimmed,
/// and at most 120 characters (a runaway title isn't sent again and
/// again).
fn short_title(t: &str) -> String {
    let t = t.trim();
    match t.char_indices().nth(120) {
        Some((at, _)) => format!("{}\u{2026}", &t[..at]),
        None => t.to_string(),
    }
}

/// What a turn's writing steps did to notes, each named as the AI's own
/// call named it (the id or slug it gave, the title it wrote, the id the
/// app gave back): no more than it saw, never a note's text.
#[derive(Default)]
struct Changed {
    /// "made note 1697 “Title”", "added to note 1697", … with how often.
    done: Vec<(String, usize)>,
}

impl Changed {
    fn note(&mut self, tool: &str, args: &Value, result: &str) {
        let id = || args["id_or_slug"].as_str().map(str::to_string).or_else(|| args["id_or_slug"].as_u64().map(|n| n.to_string()));
        let what = match tool {
            "create_note" => {
                let made = serde_json::from_str::<Value>(result).ok().and_then(|v| v["id"].as_u64());
                let title = args["title"].as_str().map(|t| format!(" \u{201C}{}\u{201D}", short_title(t))).unwrap_or_default();
                Some(match made {
                    Some(n) => format!("made note {n}{title}"),
                    None => format!("made a note{title}"),
                })
            }
            "append_to_note" | "insert_after_block" => id().map(|s| format!("added to note {s}")),
            "write_note" | "replace_block" => id().map(|s| format!("changed note {s}")),
            "add_svg" => id().map(|s| format!("added a drawing to note {s}")),
            crate::web_finds::ADD => args["note"].as_str().map(str::to_string).or_else(|| args["note"].as_u64().map(|n| n.to_string())).map(|s| format!("added a picture from the web to note {s}")),
            "add_page" => args["note"].as_str().map(str::to_string).or_else(|| args["note"].as_u64().map(|n| n.to_string())).map(|s| format!("added a page to note {s}")),
            _ => None,
        };
        if let Some(w) = what {
            match self.done.iter_mut().find(|(d, _)| *d == w) {
                Some((_, n)) => *n += 1,
                None => self.done.push((w, 1)),
            }
        }
    }

    fn words(&self) -> Option<String> {
        if self.done.is_empty() {
            return None;
        }
        let parts: Vec<String> = self.done.iter().map(|(w, n)| if *n > 1 { format!("{w} ({n} times)") } else { w.clone() }).collect();
        Some(format!("[In that answer you {}.]", parts.join("; ")))
    }
}

/// No host is left within the privacy switches and the price cap.
pub const NO_HOST: &str = "No host for this model meets the privacy and price settings right now. Choose another in the AI panel\u{2019}s model menu.";

/// OpenRouter doesn't have the model (any more).
fn gone_words(name: &str) -> String {
    format!("OpenRouter doesn\u{2019}t have {name} any more, or its name isn\u{2019}t right. Choose another in the AI panel\u{2019}s model menu.")
}

/// `x/a:free`, `x/a:nitro`: OpenRouter has no such version of the model
/// (any more), or no host for it. `None`: the name has no ending.
fn ending_words(model: &str) -> Option<String> {
    let (_, ending) = model.rsplit_once(':')?;
    Some(format!("OpenRouter has nothing for {model} right now. The \u{201C}:{ending}\u{201D} at the end asks for a special version of the model: take it off in Settings \u{2192} AI, or choose another model."))
}

/// An error answer in plain words. The status and OpenRouter's own
/// message (https://openrouter.ai/docs/api-reference/errors).
fn error_words(code: u16, said: &str, ask: &Ask) -> String {
    let lower = said.to_lowercase();
    match code {
        401 => "OpenRouter didn't accept the key. Add it again in Settings \u{2192} AI.".into(),
        402 => "Your OpenRouter account is out of credit. Add credit on openrouter.ai, then send again.".into(),
        429 => "OpenRouter says too many requests just now. Wait a moment, then send again.".into(),
        _ if lower.contains("tool") && (lower.contains("support") || lower.contains("endpoint")) => {
            format!("{} can't use tools, which the app needs. Choose another model in Settings \u{2192} AI.", ask.model)
        }
        _ if lower.contains("not a valid model") => ending_words(&ask.model).unwrap_or_else(|| gone_words(&ask.name)),
        404 if lower.contains("no endpoints found for") => ending_words(&ask.model).unwrap_or_else(|| NO_HOST.into()),
        503 if lower.contains("routing requirements") || lower.contains("no available") => NO_HOST.into(),
        _ if lower.contains("no endpoints") || lower.contains("price") => NO_HOST.into(),
        _ if said.is_empty() => format!("OpenRouter answered with an error ({code})."),
        _ => format!("OpenRouter ({code}): {said}"),
    }
}

fn network_words(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed => "Couldn't reach OpenRouter. Check the internet connection, then send again.".into(),
            ureq::ErrorKind::Io => "The connection to OpenRouter broke off or took longer than 2 minutes.".into(),
            ureq::ErrorKind::InsecureRequestHttpsOnly => "Not OpenRouter's address; nothing was sent.".into(),
            k => format!("Couldn't reach OpenRouter ({k})."),
        },
        ureq::Error::Status(code, _) => format!("OpenRouter answered with an error ({code})."),
    }
}

#[cfg(test)]
#[path = "openrouter_tests.rs"]
pub(crate) mod tests;
