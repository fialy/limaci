//! Live mode: continuous dictation → long-running `claude -p --input-format
//! stream-json` session. One subprocess per Live session, stdin fed by
//! each final transcript, stdout parsed into the agent transcript in real
//! time. Scope: no barge-in cancellation, no TTS — those are the next
//! slice.

use serde_json::{Value, json};
use std::io::Write;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex};

/// Events the stdout reader surfaces to the Workspace. Kept minimal —
/// just what we need to render.
#[derive(Debug, Clone)]
pub enum LiveEvent {
    AssistantText(String),
    /// A tool call: its name and arguments.
    ToolCall(String, Value),
    /// What a finished web call found or opened (`web_pages`).
    Web(crate::web_pages::Answer),
    /// A web tool's call, with its id: its result may come after a later
    /// call's.
    WebCall { id: String, tool: String, args: Value },
    Error(String),
    /// The model that writes this turn's answer, before its first words.
    AnsweredBy(String),
    Result,
}

/// Owned handle to the long-running Claude Code subprocess. Dropping this
/// closes stdin, which lets Claude flush, then kills the process if it
/// doesn't exit on its own.
/// How Live starts Claude Code: messages fed on stdin, streamed back.
pub(crate) fn live_command(claude: &std::path::Path, mcp_config: &std::path::Path, web: crate::web_pages::Web) -> std::process::Command {
    let mut cmd = std::process::Command::new(claude);
    cmd.arg("-p")
        .arg("--input-format")
        .arg("stream-json")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        // Claude Code keeps no copy of the session (claude-no-copy.md):
        // Live stays one process, so it needs none.
        .arg("--no-session-persistence")
        // The app's own empty folder, as a typed turn's: nothing of a
        // project's (its .claude/, its CLAUDE.md), and not library.db's.
        .current_dir(crate::claude_bin::run_folder())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    // Only our MCP server: without it Claude falls back to `sqlite3` via
    // Bash, and reaches the person's other connectors.
    crate::claude_bin::only_our_tools(&mut cmd, mcp_config, web);
    cmd
}

pub struct LiveSession {
    /// Turns for the writer thread, which owns the child's stdin: a write
    /// to a busy `claude` waits there, never in the window.
    stdin: Mutex<Option<std::sync::mpsc::Sender<String>>>,
    child: Arc<Mutex<Option<Child>>>,
    /// The session's number, from the turns' counter: its calls carry it,
    /// so once it has ended they're refused (`mcp_bridge::stop_turn`).
    turn: u64,
    /// The web it was started with, for as long as it runs: the chat's
    /// `web_run` is its last turn's, another AI's perhaps.
    pub(crate) web: crate::web_pages::Web,
    /// The model and effort it was started with, and the tools that were
    /// off: Claude Code keeps them for as long as it runs (`is_old`).
    pub(crate) chosen: crate::claude_model::Choice,
    tools_off: Option<std::collections::BTreeSet<String>>,
    /// What started it, for the next one (`again`).
    claude: std::path::PathBuf,
    mcp_config: std::path::PathBuf,
    answers: Arc<Mutex<Answers>>,
    /// What it was told of the app; `None` until `told` is first asked.
    told: Mutex<Option<Told>>,
}

/// Whether a session is done with what it was sent.
#[derive(Debug, Default)]
pub(crate) struct Answers {
    /// A turn was sent, or began, and its result hasn't come.
    open: bool,
    /// Another was sent meanwhile: Claude Code takes it into the turn
    /// under way, or gives it one of its own right after.
    more: bool,
    /// That turn's result has come: whether the other follows is seen
    /// within `MORE_WITHIN`.
    ended: Option<std::time::Instant>,
}

/// How long a turn sent during another has to begin after that one.
pub(crate) const MORE_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

impl Answers {
    pub fn sent(&mut self) {
        // (One that hasn't begun yet is still to come as well.)
        self.more = self.open || self.ended.take().is_some_and(|t| t.elapsed() < MORE_WITHIN);
        self.open = true;
    }

    /// A line of the stream: a turn begins with its `init` line, and ends
    /// with its result (or an `error` line).
    pub fn line(&mut self, v: &Value, now: std::time::Instant) {
        match v["type"].as_str() {
            Some("result" | "error") => {
                self.open = false;
                self.ended = std::mem::take(&mut self.more).then_some(now);
            }
            Some("assistant") => (self.open, self.ended) = (true, None),
            Some("system") if v["subtype"] == "init" => (self.open, self.ended) = (true, None),
            _ => {}
        }
    }

    pub fn coming(&self, now: std::time::Instant) -> bool {
        self.open || self.ended.is_some_and(|t| now.duration_since(t) < MORE_WITHIN)
    }
}

/// What a session knows of the chat and of the open note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Told {
    /// The chat shown (`Chat::shown`): its turns are the session's memory.
    pub chat: u64,
    /// Where a lock has cut it: nothing from before that is told again, so
    /// a session that knows it ends.
    pub cut: usize,
    /// The note “this note” means (its uid).
    pub note: Option<String>,
}

impl LiveSession {
    pub fn spawn(
        claude: &std::path::Path,
        mcp_config: &std::path::Path,
        web: crate::web_pages::Web,
        tx: async_channel::Sender<LiveEvent>,
    ) -> std::io::Result<Self> {
        let turn = crate::ai_journal::new_turn();
        let mut cmd = live_command(claude, mcp_config, web);
        // As typed turns; after a change the next question gets a session
        // of its own (`is_old`).
        let chosen = crate::claude_model::now();
        let tools_off = crate::ai_tools::off().ok();
        crate::claude_model::add(&mut cmd, &chosen);
        crate::mcp_bridge::for_turn(&mut cmd, turn);
        let mut cmd = cmd.spawn()?;
        let stdin = cmd.stdin.take().expect("piped");
        let stdout = cmd.stdout.take().expect("piped");
        let child = Arc::new(Mutex::new(Some(cmd)));
        let (turns, to_write) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || write_turns(stdin, to_write));
        let stdin = Mutex::new(Some(turns));

        // Stdout reader: one JSON per line. Pull out only what we render.
        let tx_reader = tx.clone();
        let child_reader = child.clone();
        let answers = Arc::new(Mutex::new(Answers::default()));
        let seen = answers.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(stdout);
            let mut health = crate::claude_health::Health::default();
            let mut by = String::new();
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let Ok(v): Result<Value, _> = serde_json::from_str(&line) else { continue };
                seen.lock().unwrap_or_else(|e| e.into_inner()).line(&v, std::time::Instant::now());
                if v["type"] == "result" {
                    by.clear();
                }
                if let Some(m) = crate::claude_model::of_line(&v).filter(|m| *m != by) {
                    by = m.to_string();
                    if tx_reader.send_blocking(LiveEvent::AnsweredBy(by.clone())).is_err() {
                        return;
                    }
                }
                let (said, stop) = health_events(&mut health, &v);
                for ev in said.into_iter().chain(if stop { Vec::new() } else { parse_events(&v) }) {
                    if tx_reader.send_blocking(ev).is_err() {
                        return;
                    }
                }
                if stop {
                    // Not a session without the app's tools.
                    if let Some(mut c) = child_reader.lock().ok().and_then(|mut g| g.take()) {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    return;
                }
            }
        });

        let (claude, mcp_config) = (claude.to_path_buf(), mcp_config.to_path_buf());
        Ok(Self { stdin, child, turn, web, chosen, tools_off, claude, mcp_config, answers, told: Mutex::new(None) })
    }

    /// A new session of the same program, with what's chosen now.
    pub(crate) fn again(&self, tx: async_channel::Sender<LiveEvent>) -> std::io::Result<Self> {
        Self::spawn(&self.claude, &self.mcp_config, crate::web_pages::Web::now(), tx)
    }

    /// Something it keeps for as long as it runs isn't what's chosen now:
    /// the model, the effort, the web or the tools. (Which notes the AI may
    /// see and change is asked at every call, `mcp_bridge`.)
    pub(crate) fn is_old(&self) -> bool {
        self.chosen != crate::claude_model::now() || self.web != crate::web_pages::Web::now() || self.tools_off != crate::ai_tools::off().ok()
    }

    /// It hasn't finished with what it was sent.
    pub(crate) fn answering(&self) -> bool {
        self.answers.lock().unwrap_or_else(|e| e.into_inner()).coming(std::time::Instant::now())
    }

    /// What it was told; `now` when nothing is known yet.
    pub(crate) fn told(&self, now: &Told) -> Told {
        self.told.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| now.clone()).clone()
    }

    pub(crate) fn tell(&self, now: Told) {
        *self.told.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
    }

    /// The number its calls carry.
    pub(crate) fn turn(&self) -> u64 {
        self.turn
    }

    /// Its `claude` hasn't ended.
    pub(crate) fn running(&self) -> bool {
        self.child.lock().is_ok_and(|mut c| c.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))))
    }

    /// Send one user turn into the running session.
    pub fn send_user(&self, text: &str) {
        let msg = json!({
            "type": "user",
            "message": { "role": "user", "content": text }
        });
        let line = format!("{}\n", msg);
        self.answers.lock().unwrap_or_else(|e| e.into_inner()).sent();
        if let Ok(guard) = self.stdin.lock()
            && let Some(turns) = guard.as_ref()
        {
            let _ = turns.send(line);
        }
    }
}

/// Each turn onto the child's stdin, in order, until the session closes
/// (the stdin with it) or the child goes.
fn write_turns(mut stdin: ChildStdin, turns: std::sync::mpsc::Receiver<String>) {
    for line in turns {
        if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
            return;
        }
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        // Whatever it still sends, or its tool server still works off,
        // is refused.
        crate::mcp_bridge::stop_turn(self.turn);
        if let Ok(mut g) = self.stdin.lock() {
            *g = None;
        }
        // Killed here (SIGKILL through its handle, which doesn't wait), so
        // it's gone even when the app quits right after; reaped on its own
        // thread: a child slow to go doesn't hold the window.
        if let Some(mut c) = self.child.lock().ok().and_then(|mut g| g.take()) {
            let _ = c.kill();
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}

/// What the stream's fields say, as Live's events (`claude_health`):
/// an error in their words before a turn's result when they name a
/// cause, and, when init says our tools won't load, that error and a stop.
pub(crate) fn health_events(h: &mut crate::claude_health::Health, v: &Value) -> (Vec<LiveEvent>, bool) {
    use crate::claude_health::{PanelState, TOOLS_DIDNT_LOAD, shown_error};
    h.see(v);
    if h.stop_now() {
        return (vec![LiveEvent::Error(TOOLS_DIDNT_LOAD.into())], true);
    }
    if v["type"].as_str() != Some("result") {
        return (Vec::new(), false);
    }
    let state = h.state();
    let said = match state {
        // A plain error or a good turn: Live says what it always did.
        PanelState::Fine | PanelState::Error => Vec::new(),
        _ => vec![LiveEvent::Error(shown_error(&state, true, "", crate::helper_check::last_signed_in()))],
    };
    h.next_turn();
    (said, false)
}

/// Shred a stream-json event into zero or more UI events. The claude CLI
/// nests assistant deltas inside `message.content[]`; we pull out `text`
/// and `tool_use` and drop everything else.
pub(crate) fn parse_events(v: &Value) -> Vec<LiveEvent> {
    let mut out = Vec::new();
    match v["type"].as_str().unwrap_or("") {
        // A model that can't be used: `health_events` says it, plainly.
        "assistant" if v["error"] == "model_not_found" => {}
        "assistant" => {
            if let Some(content) = v["message"]["content"].as_array() {
                for item in content {
                    match item["type"].as_str().unwrap_or("") {
                        "text" => {
                            if let Some(t) = item["text"].as_str() {
                                out.push(LiveEvent::AssistantText(t.to_string()));
                            }
                        }
                        "tool_use" => {
                            let name = item["name"].as_str().unwrap_or("?").to_string();
                            let args = item["input"].clone();
                            out.push(match crate::live_steps::is_web(&name) {
                                true => LiveEvent::WebCall { id: item["id"].as_str().unwrap_or_default().into(), tool: name, args },
                                false => LiveEvent::ToolCall(name, args),
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => out.extend(crate::web_pages::answer(v).map(LiveEvent::Web)),
        "result" => out.push(LiveEvent::Result),
        "error" => {
            if let Some(m) = v["message"].as_str() {
                out.push(LiveEvent::Error(m.to_string()));
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
#[path = "live_io_tests.rs"]
mod io_tests;

#[cfg(test)]
mod health_tests {
    use super::{LiveEvent, health_events};
    use crate::claude_health::{Health, TOOLS_DIDNT_LOAD};
    use serde_json::json;

    fn said(evs: &[LiveEvent]) -> Vec<String> {
        evs.iter().map(|e| if let LiveEvent::Error(t) = e { t.clone() } else { "other".into() }).collect()
    }

    /// Live's session is stopped when init says our tools won't load, and
    /// a turn's named cause is said before its result, once per turn.
    #[test]
    fn live_reads_the_fields() {
        let mut h = Health::default();
        let (evs, stop) = health_events(&mut h, &json!({ "type": "system", "subtype": "init", "mcp_servers": [{ "name": crate::claude_health::OUR_SERVER, "status": "needs-auth" }] }));
        assert!(stop);
        assert_eq!(said(&evs), [TOOLS_DIDNT_LOAD]);

        let mut h = Health::default();
        let up = json!({ "type": "system", "subtype": "init", "mcp_servers": [{ "name": crate::claude_health::OUR_SERVER, "status": "connected" }] });
        let (evs, stop) = health_events(&mut h, &up);
        assert!(evs.is_empty() && !stop);
        let _ = health_events(&mut h, &json!({ "type": "system", "subtype": "api_retry", "error": "rate_limit" }));
        let (evs, stop) = health_events(&mut h, &json!({ "type": "result", "is_error": true }));
        assert!(!stop);
        assert!(said(&evs)[0].contains("usage limit"), "{:?}", said(&evs));
        // The next turn starts clean, with init's finding kept.
        let (evs, _) = health_events(&mut h, &json!({ "type": "result", "is_error": false }));
        assert!(evs.is_empty());
    }
}
