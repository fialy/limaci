//! Live with an AI that's paid for each question (OpenRouter): when what's
//! said goes, what a Live session may cost, and what's said about it.
//!
//! - **When it goes** (`Sends`): once, when he's done talking, or after
//!   every short pause, or only by hand. What's said while an answer comes
//!   waits for it (`Workspace::live_wait`), so no answer is paid for and
//!   thrown away.
//! - **What it may cost** (`Purse`): before a step is asked, the most it can
//!   cost is held; when that doesn't fit in the session's limit, nothing is
//!   sent and Live turns off. What OpenRouter says it cost takes its place.
//!   A step whose cost never came (stopped, cut off) counts as held toward
//!   the limit, and is said apart from what was spent.
//!   How much a step reads is reckoned (`openrouter::most_tokens`), so
//!   going a little over stays possible.
//! - **Nobody there:** after `UNATTENDED` messages in a row without a key
//!   or a click, the next one waits in the field.

use crate::app::Provider;
use crate::chat_usage::exact;
use crate::live_pause::Pause;
use std::sync::{Arc, Mutex};

pub const SENDS_KEY: &str = "ai.openrouter_live_sends";
/// The most one Live session may cost, in cents.
pub const LIMIT_KEY: &str = "ai.openrouter_live_limit_cents";
pub const LIMIT_DEFAULT: u32 = 50;

/// The limits offered: cents, their words, their id.
pub const LIMITS: &[(u32, &str, &str)] =
    &[(10, "10 cents", "live-limit-10"), (25, "25 cents", "live-limit-25"), (50, "50 cents", "live-limit-50"), (100, "$1", "live-limit-100"), (200, "$2", "live-limit-200")];

/// When what's said in Live goes to OpenRouter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sends {
    /// Collected, and sent once: after a longer quiet, or by hand.
    Done,
    /// After every short pause, as with the other AIs.
    EachPause,
    ByHand,
}

/// `Sends` as offered: its words, its id.
pub const SENDS: &[(Sends, &str, &str)] = &[
    (Sends::Done, "When I\u{2019}m done talking", "live-sends-done"),
    (Sends::EachPause, "After every short pause", "live-sends-pause"),
    (Sends::ByHand, "When I press Send", "live-sends-hand"),
];

impl Sends {
    pub fn to_meta(self) -> &'static str {
        match self {
            Sends::Done => "done",
            Sends::EachPause => "pause",
            Sends::ByHand => "send",
        }
    }

    /// As saved; until it is, after every short pause, as with the other AIs
    /// (owner, 2026-12-31), or by hand if he sends to those (`pause`) by hand.
    pub fn from_meta(v: Option<&str>, pause: Pause) -> Sends {
        SENDS.iter().map(|s| s.0).find(|s| Some(s.to_meta()) == v).unwrap_or(if pause == Pause::OnlyOnSend { Sends::ByHand } else { Sends::EachPause })
    }

    /// The pause that sends, `pause` being the one set for the other AIs.
    pub fn pause(self, pause: Pause) -> Pause {
        match self {
            Sends::Done => Pause::WhenDone,
            Sends::EachPause if pause == Pause::OnlyOnSend => Pause::default(),
            Sends::EachPause => pause,
            Sends::ByHand => Pause::OnlyOnSend,
        }
    }

    /// Its second line in Settings.
    pub fn about(self) -> &'static str {
        match self {
            Sends::Done => "Your words go together after 5 seconds of quiet, or when you press Send. Change them in the field, and they wait for Send.",
            Sends::EachPause => "Each part goes by itself, so you usually pay for more answers.",
            Sends::ByHand => crate::settings_overlay::SENDS_BY_HAND,
        }
    }
}

/// A limit in cents as saved, if it's one offered.
pub fn limit_from_meta(v: Option<&str>) -> u32 {
    v.and_then(|v| v.parse().ok()).filter(|c| LIMITS.iter().any(|l| l.0 == *c)).unwrap_or(LIMIT_DEFAULT)
}

/// The pause that sends what's said in Live with `p`, as set now.
pub fn pause_with(p: Provider) -> Pause {
    let pause = crate::live_pause::pause();
    if p != Provider::OpenRouter {
        return pause;
    }
    Sends::from_meta(crate::persistence::read_meta(SENDS_KEY).as_deref(), pause).pause(pause)
}

/// So many messages in a row may go without a key or a click.
pub const UNATTENDED: u8 = 10;
pub const STILL_THERE: &str = "Live has sent 10 messages without a key press or a click, so it\u{2019}s waiting in case you\u{2019}ve walked away. Your words are in the field: press Send to go on.";

/// A step has room for at least this many tokens, or isn't asked.
const ROOM_AT_LEAST: u32 = 1_000;

/// What one Live session may cost, and has.
#[derive(Debug)]
pub struct Purse {
    limit: f64,
    now: Mutex<Now>,
}

#[derive(Debug, Default)]
struct Now {
    /// Dollars, as OpenRouter reported them.
    spent: f64,
    /// The most that steps without a price (stopped, cut off) can have
    /// cost: far more than they did, as a rule, so it's never said as
    /// what was spent.
    maybe: f64,
    /// Held for steps under way.
    held: f64,
    /// A step didn't fit.
    over: bool,
}

/// The most a step can cost, held in its purse. Dropped without a price, it
/// counts in full.
#[derive(Debug)]
pub struct Hold {
    purse: Arc<Purse>,
    most: f64,
    paid: Option<f64>,
}

impl Purse {
    pub fn new(limit: f64) -> Arc<Purse> {
        Arc::new(Purse { limit, now: Mutex::default() })
    }

    /// A new session's, with the limit as set now.
    pub fn as_set() -> Arc<Purse> {
        let cents = limit_from_meta(crate::persistence::read_meta(LIMIT_KEY).as_deref());
        Purse::new(f64::from(cents) / 100.)
    }

    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// For a step that costs at most `reads` dollars to read and `each` per
    /// token it writes, up to `room` tokens: how many it may write, and the
    /// hold. `None`: too little is left, and Live is over.
    pub fn hold(self: &Arc<Self>, reads: f64, each: f64, room: u32) -> Option<(u32, Hold)> {
        let mut now = self.now();
        let left = self.limit - now.spent - now.maybe - now.held - reads;
        let fits = if each > 0. { (left / each).max(0.).min(f64::from(room)) as u32 } else { room };
        if left < 0. || fits < room.min(ROOM_AT_LEAST) {
            now.over = true;
            return None;
        }
        let most = reads + f64::from(fits) * each;
        now.held += most;
        Some((fits, Hold { purse: self.clone(), most, paid: None }))
    }

    /// A step didn't fit any more.
    pub fn over(&self) -> bool {
        self.now().over
    }

    /// What it has cost: what OpenRouter reported, and the most that steps
    /// without a price can have added. (Not a step under way.)
    pub fn cost(&self) -> (f64, f64) {
        let now = self.now();
        (now.spent, now.maybe)
    }

    /// The same at the session's end: a step still under way may be paid
    /// for too.
    fn cost_at_end(&self) -> (f64, f64) {
        let now = self.now();
        (now.spent, now.maybe + now.held)
    }

    /// A cost in words: "$0.0113", or from what to what it can have been.
    fn cost_words(cost: (f64, f64)) -> String {
        match cost {
            (s, m) if s <= 0. && m <= 0. => "nothing".into(),
            (s, m) if m <= 0. => exact(s),
            (s, m) if s <= 0. => format!("at most {}", exact(m)),
            (s, m) => format!("between {} and {}", exact(s), exact(s + m)),
        }
    }

    /// Behind Usage while Live is on.
    pub fn so_far(&self) -> String {
        format!("This Live session has cost {} so far. It stops at {}.", Self::cost_words(self.cost()), money(self.limit))
    }

    /// Under the field, once `NEAR` of the limit is used.
    pub fn near_limit(&self) -> Option<String> {
        let (spent, maybe) = self.cost();
        (spent + maybe >= NEAR * self.limit).then(|| format!("Live stops soon, at {}", money(self.limit)))
    }

    /// Why Live is off, when a step didn't fit.
    pub fn over_words(&self) -> String {
        format!(
            "Live is off, because the next step could cost more than your limit of {} for one Live session allows. It has cost {}. Press the microphone to start a new session, or change the limit in Settings \u{2192} AI.",
            money(self.limit),
            Self::cost_words(self.cost_at_end())
        )
    }

    /// The last line of a session that cost something.
    pub fn end_words(&self) -> Option<String> {
        let (spent, maybe) = self.cost_at_end();
        (spent + maybe > 0.).then(|| format!("This Live session cost {}.", Self::cost_words((spent, maybe))))
    }
}

/// So much of the limit is close to it.
const NEAR: f64 = 0.8;

impl Hold {
    /// The step's price came, or it's known to have cost nothing.
    pub fn paid(mut self, dollars: f64) {
        self.paid = Some(dollars);
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut now = self.purse.now();
        now.held = (now.held - self.most).max(0.);
        // Nothing left but the sums' own rounding.
        if now.held < 1e-12 {
            now.held = 0.;
        }
        // Never a number that isn't one, nor money back.
        match self.paid.filter(|p| p.is_finite() && *p >= 0.) {
            Some(p) => now.spent += p,
            None => now.maybe += self.most,
        }
    }
}

/// A limit, for someone who doesn't know what a token is: whole cents,
/// dollars from $1. Not for what was spent: it rounds up.
pub fn money(dollars: f64) -> String {
    let cents = (dollars * 100. - 1e-9).ceil().max(0.);
    match cents {
        _ if dollars < 0.01 - 1e-9 => "less than 1 cent".into(),
        c if c < 2. => "1 cent".into(),
        c if c < 100. => format!("{c:.0} cents"),
        c if c % 100. == 0. => format!("${:.0}", c / 100.),
        c => format!("${:.2}", c / 100.),
    }
}

/// The chat's line for a question whose step wasn't asked.
pub const NOT_ANSWERED: &str = "This question isn\u{2019}t answered (in full), because the Live session\u{2019}s price limit came first.";

#[cfg(test)]
#[path = "live_paid_tests.rs"]
mod tests;
