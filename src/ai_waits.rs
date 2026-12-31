//! The AI's commands that show another note, tab or split wait while keys
//! are pressed, so no letter lands (or runs, with Vim keys) where it
//! wasn't meant to: until no key came for `QUIET`. After `AT_MOST` of
//! typing they're done without taking the place (`run_behind`). Deleting
//! the open note waits too, and then isn't done. Commands that come
//! meanwhile wait behind them, in their order. Other changes to a note by
//! its id don't wait.

use crate::app::Workspace;
use crate::mcp_bridge::{Call, route_now, stopped};
use gpui::{App, BorrowAppContext as _, Context, Global};
use learning_skills_core::DocId;
use serde_json::Value;
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// No key for this long: he has paused.
pub(crate) const QUIET: Duration = Duration::from_secs(1);
/// Typing goes on: no longer than this.
pub(crate) const AT_MOST: Duration = Duration::from_secs(10);
/// How often a waiting command looks.
const LOOK: Duration = Duration::from_millis(50);

/// Those that show another note than the one in front, or may.
/// And the one that hides the AI panel, which he may be typing in.
const MOVES: &[&str] = &[
    "note.new", "note.open", "show.scroll_to", "show.highlight", "sidebar.previous", "sidebar.next", "nav.back", "nav.forward",
    "tree.parent", "tree.child", "tree.next", "tree.previous", "panel.agent", "tab.new", "tab.close", "tab.reopen", "tab.next", "tab.previous", "tab.go",
];

struct Waiting {
    call: Call,
    since: Instant,
}

#[derive(Default)]
struct Typing {
    last_key: Option<Instant>,
    waiting: VecDeque<Waiting>,
    /// One of those waiting went behind: an edit "where you are" sent
    /// after it was meant for a note that isn't in front.
    went_behind: bool,
    /// The note each caller (its turn) had opened or made behind, until it
    /// moves again: what it writes "where you are" next is meant for that.
    behind: BTreeMap<Option<u64>, DocId>,
}

impl Global for Typing {}

thread_local! {
    /// The call that runs now waited its longest: he's typing still.
    static BEHIND: Cell<bool> = const { Cell::new(false) };
}

pub fn init(cx: &mut App) {
    cx.set_global(Typing::default());
    // Every key, also one a Vim command takes.
    cx.intercept_keystrokes(|_, _, cx| key(cx)).detach();
}

/// A key came (also one an input method takes for itself, as for Japanese
/// or an accent, which no interceptor sees).
pub(crate) fn key(cx: &mut App) {
    let now = cx.background_executor().now();
    if cx.has_global::<Typing>() {
        cx.update_global::<Typing, _>(|t, _| t.last_key = Some(now));
    }
}

/// `call` would show another note than the one he has open.
fn moves(call: &Call, cx: &App) -> bool {
    match call.tool.as_str() {
        "run_command" => MOVES.contains(&call.args["id"].as_str().unwrap_or_default()),
        DELETE => deletes_open(call, cx),
        _ => false,
    }
}

const DELETE: &str = "delete_note";

/// The note it deletes, or one under it, is the open one.
fn deletes_open(call: &Call, cx: &App) -> bool {
    let Some(ws) = crate::mcp_bridge::call_window(cx).and_then(|w| w.read(cx).ok()) else { return false };
    let (Some(open), Ok(access)) = (ws.current, crate::ai_lock::access()) else { return false };
    crate::mcp::plan(ws.lib(cx), &access, &call.tool, &call.args).is_ok_and(|p| p.notes.contains(&open))
}

fn typing(cx: &App) -> bool {
    let now = cx.background_executor().now();
    cx.try_global::<Typing>().and_then(|t| t.last_key).is_some_and(|k| now.saturating_duration_since(k) < QUIET)
}

/// `call` applied now, or once he has paused.
pub(crate) fn take(call: Call, cx: &mut App) {
    if let Some(call) = unless_typing(call, cx) {
        go(call, Duration::ZERO, cx);
    }
}

fn say(call: Call, said: &str) {
    let _ = call.reply.send(Ok(vec![serde_json::json!({ "type": "text", "text": said })]));
}

const ELSEWHERE: &str = "Not done: the person has been typing, so another note than you meant is in front. Change yours by its id.";

fn edits_here(call: &Call) -> bool {
    call.tool == "run_command" && crate::app::commands::EDITS_HERE.contains(&call.args["id"].as_str().unwrap_or_default())
}

/// `call` applied, unless it would write in his note what was meant for
/// the one that opened behind it.
fn go(call: Call, waited: Duration, cx: &mut App) {
    if !stopped(&call) {
        let front = crate::mcp_bridge::call_window(cx).and_then(|w| w.read(cx).ok()).and_then(|ws| ws.current);
        let meant = cx.try_global::<Typing>().and_then(|t| t.behind.get(&call.turn).copied());
        if edits_here(&call) && meant.is_some() && meant != front {
            return say(call, ELSEWHERE);
        }
        if meant.is_some() && !BEHIND.get() && moves(&call, cx) {
            cx.global_mut::<Typing>().behind.remove(&call.turn);
        }
    }
    route_now(call, waited, cx);
}

/// `call`, if it can go now. `None`: it waits, and answers later.
fn unless_typing(call: Call, cx: &mut App) -> Option<Call> {
    let Some(waits) = cx.try_global::<Typing>().map(|t| !t.waiting.is_empty()) else { return Some(call) };
    let after = waits && call.tool == "run_command";
    if !after && !(typing(cx) && moves(&call, cx)) {
        return Some(call);
    }
    let since = cx.background_executor().now();
    cx.update_global::<Typing, _>(|t, _| t.waiting.push_back(Waiting { call, since }));
    if !waits {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                if !cx.update(let_go) {
                    return;
                }
            }
        })
        .detach();
    }
    None
}

/// Those that needn't wait any more go, in their order; the stopped ones
/// are answered at once. Whether any still wait.
fn let_go(cx: &mut App) -> bool {
    loop {
        let now = cx.background_executor().now();
        let quiet = !typing(cx);
        let waiting = &cx.global::<Typing>().waiting;
        let gone = waiting.iter().position(|w| stopped(&w.call));
        let first = waiting.front().is_some_and(|w| quiet || now >= w.since + AT_MOST || !moves(&w.call, cx));
        let next = cx.update_global::<Typing, _>(|t, _| t.waiting.remove(gone.or(first.then_some(0))?));
        let Some(w) = next else {
            return cx.update_global::<Typing, _>(|t, _| {
                t.went_behind &= !t.waiting.is_empty();
                !t.waiting.is_empty()
            });
        };
        let behind = !quiet && !stopped(&w.call) && moves(&w.call, cx);
        let not_done = if behind && w.call.tool == DELETE {
            Some("Not deleted: the person is still writing with this note open. Delete it later only if they still want that.")
        } else if !stopped(&w.call) && cx.global::<Typing>().went_behind && edits_here(&w.call) {
            Some(ELSEWHERE)
        } else {
            None
        };
        if let Some(said) = not_done {
            say(w.call, said);
            continue;
        }
        BEHIND.set(behind);
        if behind {
            cx.update_global::<Typing, _>(|t, _| t.went_behind = true);
        }
        go(w.call, now.saturating_duration_since(w.since), cx);
        BEHIND.set(false);
    }
}

/// The command `id` that's asked for now goes behind what he types in.
pub(crate) fn behind(id: &str) -> bool {
    BEHIND.get() && MOVES.contains(&id)
}

/// The call that runs now had `note` opened behind.
fn meant_for(note: DocId, cx: &mut App) {
    cx.global_mut::<Typing>().behind.insert(crate::ai_journal::applying_turn(), note);
}

impl Workspace {
    /// What `run_command` does for a command that waited its longest: a
    /// note opens in a tab behind, and nothing else moves. The keys, the
    /// caret and the note in front stay.
    pub(crate) fn run_behind(&mut self, id: &str, args: &Value, window: &mut gpui::Window, cx: &mut Context<Self>) -> Result<String, String> {
        const TYPING: &str = "The person is typing, so their own note stays in front.";
        crate::app::commands::check(id, args, crate::app::commands::By::Ai)?;
        match id {
            "note.new" => {
                let note = self.note_behind(window, cx);
                meant_for(note, cx);
                Ok(format!("Made a new, empty note (id {}, slug {}), untitled, in a tab behind; write in it by its id. {} {TYPING}", note.0, self.lib(cx).slug(note).unwrap_or_default(), crate::app::commands::UNTITLED))
            }
            "note.open" | "show.scroll_to" | "show.highlight" => {
                let note = crate::app::commands::note_arg(self.lib(cx), args, "note")?;
                if self.current == Some(note) {
                    return Ok("That note is open in front already. The person is typing in the app, so nothing was moved.".into());
                }
                self.open_in_new_tab(note, true, window, cx);
                meant_for(note, cx);
                let title = learning_skills_core::links::shown_title(&self.lib(cx).get(note).map(|d| d.title.text.clone()).unwrap_or_default());
                Ok(format!("Opened \u{201C}{title}\u{201D} in a tab behind. {TYPING}"))
            }
            _ => Ok(format!("Not done: the person has been typing all this time. {TYPING} Do it later only if it still matters.")),
        }
    }
}

#[cfg(test)]
#[path = "ai_waits_tests.rs"]
mod tests;
