//! The snail Limaci as it was on the AI panel's message box (2026-12-28):
//! it came when the panel opened, looked at what you typed, and showed what
//! the assistant did. Not there any more (the owner, 2026-12-29), and since
//! 2026-12-30 not on the welcome screen either: nothing uses it.
//!
//! - `moves`: how it moves. `draw`: how it looks, and where it stands.
//! - here: which way it comes, and what it shows for a turn.

pub(crate) mod draw;
pub(crate) mod moves;

use crate::chat::{Activity, Chat};
use gpui::App;
use moves::{ARRIVALS, Act, Arrival};
use std::cell::Cell;
use std::hash::{BuildHasher, RandomState};

#[cfg(test)]
thread_local! {
    static TEST_ON: Cell<bool> = const { Cell::new(false) };
}

/// Tests of the app's other parts run without it: they count frames and
/// look for the pill's mark, which it changes. Its own turn it on.
#[cfg(test)]
pub(crate) fn on() -> bool {
    TEST_ON.get()
}

#[cfg(not(test))]
pub(crate) const fn on() -> bool {
    true
}

// ---- how it comes ----

/// The way it came last, with this Mac's other view settings (never synced).
const LAST_KEY: &str = "ai.snail_came";

thread_local! {
    static LAST: Cell<Option<Arrival>> = const { Cell::new(None) };
}

/// At launch (`app::init`).
pub(crate) fn init() {
    let was = crate::persistence::read_meta(LAST_KEY);
    LAST.set(ARRIVALS.into_iter().find(|a| was.as_deref() == Some(a.name())));
}

/// Peek the very first time, then any but the last one.
fn pick(last: Option<Arrival>, chance: u64) -> Arrival {
    let Some(last) = last else { return Arrival::Peek };
    let others = ARRIVALS.into_iter().filter(|a| *a != last);
    let n = others.clone().count() as u64;
    others.into_iter().nth((chance % n) as usize).unwrap_or_default()
}

/// The way it comes now; kept for the next time.
fn next_arrival(cx: &mut App) -> Arrival {
    // (A new `RandomState` is seeded anew.)
    let how = pick(LAST.get(), RandomState::new().hash_one(0));
    LAST.set(Some(how));
    // Not in the middle of drawing.
    cx.defer(move |_| crate::persistence::write_meta(LAST_KEY, how.name()));
    how
}

/// Whether the snail is there in `ws`'s window, so its pill needs no mark.
pub(crate) fn shown(ws: &crate::app::Workspace) -> bool {
    on() && draw::shown(ws.agent_field.entity_id())
}

// ---- which state ----

/// What the snail shows for what the assistant does.
fn act_of(activity: &Activity) -> Act {
    match activity {
        Activity::Starting | Activity::Loading | Activity::Thinking => Act::Thinking,
        Activity::Answering => Act::Writing,
        Activity::TakingIn(_) | Activity::Reading(_) | Activity::Searching | Activity::Writing(_) | Activity::Making | Activity::Working => Act::Reading,
    }
}

/// A running turn's state, and none without a turn.
fn act_now(chat: &Chat) -> Option<Act> {
    chat.busy().then(|| act_of(&chat.activity))
}

/// Whether the last turn went through: neither stopped nor failed.
fn went_well(log: &[crate::agent_panel::Line]) -> bool {
    use crate::agent_panel::Line;
    let own = log.iter().rev().take_while(|l| !matches!(l, Line::User(_)));
    !own.into_iter().any(|l| matches!(l, Line::Error(_)) || matches!(l, Line::System(t) if t == crate::chat::STOPPED))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
