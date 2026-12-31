//! A round and the clocks (docs/parked/design/hub-clock-check.md).
//!
//! The hub refuses a whole push if one change in it is stamped more than
//! ten minutes ahead of its own time (`ClockRefusal`). If this device's
//! wall clock agrees with the hub's, only its stamps ran ahead: its
//! waiting changes get new times and go in the same round
//! (`clock::restamp`). If the two wall clocks differ, one of them is
//! wrong, and only a person can say which: the changes wait, the pull
//! goes on, and the round says so.

use crate::{Change, Event};
use learning_skills_store::hlc::{self, MAX_AHEAD_MS};
use learning_skills_store::log::{self, NoteSync};
use learning_skills_store::{clock, now_ms};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::HashSet;

/// The hub refused a push for a change's clock: nothing of it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockRefusal {
    /// Not a clock in the form (`bad_clock`); otherwise one too far ahead
    /// (`clock_ahead`).
    pub bad: bool,
    /// The hub's time.
    pub hub_ms: u64,
    /// The first change refused.
    pub change: String,
    /// The changes of the push the hub doesn't have, by id.
    pub new: Vec<String>,
}

impl std::fmt::Display for ClockRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.bad {
            write!(f, "a change's time can't be read, so nothing was taken")
        } else {
            write!(f, "a change's time is more than 10 minutes ahead, so nothing was taken; check Date & Time on your devices")
        }
    }
}

impl ClockRefusal {
    /// The answer both HTTP hubs give, with status 409. (`message` is for
    /// a device from before this, which shows it as any refusal.)
    pub fn to_json(&self) -> Value {
        json!({
            "error": if self.bad { "bad_clock" } else { "clock_ahead" },
            "message": self.to_string(),
            "hub_ms": self.hub_ms,
            "change": self.change,
            "new": self.new,
        })
    }

    /// From a 409's body; `None` if it isn't one, or isn't whole.
    pub fn from_json(v: &Value) -> Option<ClockRefusal> {
        let bad = match v.get("error")?.as_str()? {
            "clock_ahead" => false,
            "bad_clock" => true,
            _ => return None,
        };
        let id = |v: &Value| v.as_str().filter(|s| crate::valid_change_id(s)).map(str::to_string);
        Some(ClockRefusal {
            bad,
            hub_ms: v.get("hub_ms")?.as_u64()?,
            change: id(v.get("change")?)?,
            new: v.get("new")?.as_array()?.iter().filter_map(id).collect(),
        })
    }
}

/// In every sentence of `ClockReport::message` and the Mac's card, so a
/// screen can tell them from errors it says in words of its own.
pub const CLOCK_WORDS: &str = "Date & Time";

/// What a round found out about the clocks.
#[derive(Debug, Default)]
pub struct ClockReport {
    /// This device's clock and the hub's differ by this many minutes,
    /// more than the limit.
    pub apart_min: Option<u64>,
    /// The hub refused changes for their time, and they wait.
    pub refused: bool,
    /// Changes that wait for their own time to come: another device's
    /// clock, or sent again for a hub that lost them.
    pub kept_back: usize,
    /// Changes given a new time.
    pub restamped: usize,
    /// Not to go this round (`clock::set_aside`).
    pub(crate) aside: HashSet<String>,
    /// Given a new time this round: refused again, it isn't tried again.
    fixed: HashSet<String>,
}

impl ClockReport {
    /// Why changes wait, in words for a screen; `None` if none do.
    /// `hub`: what the hub is called ("the Mac", "the server").
    pub fn message(&self, hub: &str) -> Option<String> {
        if let Some(n) = self.apart_min.filter(|_| self.refused) {
            return Some(format!(
                "This device\u{2019}s clock and {hub}\u{2019}s differ by {n} minutes, so changes can\u{2019}t be sent. They\u{2019}re kept here. Turn on Set Automatically in Date & Time."
            ));
        }
        if self.refused {
            return Some(format!("Some changes carry a time {hub} doesn\u{2019}t accept, so they can\u{2019}t be sent. They\u{2019}re kept here. Check Date & Time on your devices."));
        }
        match self.kept_back {
            0 => None,
            1 => Some("1 change carries a time in the future, so it can\u{2019}t be sent yet. It\u{2019}s kept here. Check Date & Time on your devices.".into()),
            n => Some(format!("{n} changes carry a time in the future, so they can\u{2019}t be sent yet. They\u{2019}re kept here. Check Date & Time on your devices.")),
        }
    }

    /// The hub's time, from an answer of its (`Transport::hub_time`).
    pub(crate) fn saw(&mut self, conn: &Connection, hub_ms: u64, own_ms: u64) -> rusqlite::Result<()> {
        clock::saw_hub_time(conn, hub_ms, own_ms)?;
        let apart = hub_ms.abs_diff(own_ms);
        self.apart_min = (apart > MAX_AHEAD_MS).then_some((apart + 30_000) / 60_000);
        Ok(())
    }

    /// The hub refused `batch` for a clock: put right (push again), or
    /// `refused` is set (nothing more goes this round). All in one
    /// transaction.
    pub(crate) fn on_refusal(&mut self, conn: &Connection, batch: &[Change], r: &ClockRefusal) -> rusqlite::Result<()> {
        learning_skills_store::in_tx(conn, || {
            // The hub holds none of these: they can still be changed. One
            // it didn't name it may hold (an answer was lost), so it isn't
            // touched. Nor is one whose own clock is fine: it goes as it
            // was sent, and a device that had it from a hub since
            // restored would skip it changed under the same id.
            for c in batch.iter().filter(|c| r.new.contains(&c.id) && hlc::fault_of(c.op.kind(), &c.hlc, r.hub_ms).is_some()) {
                conn.execute("UPDATE pending_changes SET sent = 0 WHERE change_id = ?", params![c.id])?;
            }
            self.saw(conn, r.hub_ms, now_ms())?;
            self.refused = true;
            if self.apart_min.is_some() || crate::restate::is_on(conn) {
                return Ok(());
            }
            let fixed = clock::restamp(conn, r.hub_ms)?;
            let (aside, far) = clock::set_aside(conn, r.hub_ms)?;
            // The change refused must be one of those, or the same push
            // would be refused for ever.
            let first_time = !self.fixed.contains(&r.change) && !self.aside.contains(&r.change);
            self.refused = !(first_time && (fixed.contains(&r.change) || aside.contains(&r.change)));
            self.restamped += fixed.len();
            self.fixed.extend(fixed);
            self.aside = aside;
            self.kept_back = far;
            Ok(())
        })
    }
}

/// Titles and places set here over ones whose clock is later (`Later`):
/// once ours has gone, the later one wins here as it does on every other
/// device, and it's said. In the batch's transaction, before its changes.
/// Returns the notes changed.
pub(crate) fn settle(conn: &Connection, events: &mut Vec<Event>) -> rusqlite::Result<Vec<String>> {
    let mut l = clock::later(conn);
    if l == clock::Later::default() {
        return Ok(Vec::new());
    }
    let place_waits = |uid: &str| -> rusqlite::Result<bool> {
        let sql = "SELECT 1 FROM pending_changes WHERE uid = ? AND pushed = 0 AND kind IN ('created', 'moved') LIMIT 1";
        Ok(conn.query_row(sql, [uid], |_| Ok(())).optional()?.is_some())
    };
    let name_of = |h: &str| match hlc::Hlc::parse(h) {
        Some(h) if h.device == log::device_id(conn) => log::device_name(conn),
        _ => "another device".to_string(),
    };
    let mut changed = Vec::new();
    for (uid, (title, h)) in std::mem::take(&mut l.titles) {
        if clock::title_waits(conn, &uid)? {
            l.titles.insert(uid, (title, h));
            continue;
        }
        if let Some(mut ns) = NoteSync::load(conn, &uid)? {
            if h.as_str() > hlc::as_stored(&ns.title_hlc) {
                let ours = std::mem::replace(&mut ns.title, title.clone());
                if ours != title && !ns.deleted {
                    events.push(Event::TitleDropped { uid: uid.clone(), kept: title, dropped: ours, device: name_of(&h) });
                }
                ns.title_hlc = h;
                ns.save(conn)?;
                changed.push(uid);
            }
        } else if learning_skills_store::chat::chats_synced(conn) {
            let here: Option<(String, Option<String>)> =
                conn.query_row("SELECT title, title_hlc FROM chats WHERE uid = ?", [&uid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            if let Some((ours, at)) = here
                && h.as_str() > hlc::as_stored(at.as_deref().unwrap_or_default())
            {
                conn.execute("UPDATE chats SET title = ?, title_hlc = ? WHERE uid = ?", params![title, h, uid])?;
                if ours != title {
                    events.push(Event::ChatTitleDropped { chat: uid, kept: title, dropped: ours, device: name_of(&h) });
                }
            }
        }
    }
    let mut again = Vec::new();
    for uid in std::mem::take(&mut l.places) {
        if place_waits(&uid)? {
            l.places.insert(uid);
        } else {
            again.extend(NoteSync::load(conn, &uid)?);
        }
    }
    if !again.is_empty() {
        crate::apply::replay(conn)?;
        for was in again {
            let Some(ns) = NoteSync::load(conn, &was.uid)? else { continue };
            if ns.parent_uid != was.parent_uid && !ns.deleted {
                events.push(Event::PlaceDropped {
                    uid: ns.uid.clone(),
                    kept_parent: ns.parent_uid.clone(),
                    dropped_parent: was.parent_uid,
                    ours_lost: true,
                    device: name_of(&ns.place_hlc),
                });
            }
            changed.push(ns.uid);
        }
    }
    clock::set_later(conn, &l)?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_reads_back_and_one_that_isnt_whole_is_none() {
        let r = ClockRefusal { bad: false, hub_ms: 7, change: "a-1".into(), new: vec!["a-1".into(), "b".into()] };
        assert_eq!(r.to_json()["error"], "clock_ahead");
        assert_eq!(ClockRefusal::from_json(&r.to_json()), Some(r.clone()));
        let bad = ClockRefusal { bad: true, ..r.clone() };
        assert_eq!(bad.to_json()["error"], "bad_clock");
        assert_eq!(ClockRefusal::from_json(&bad.to_json()), Some(bad));
        for (key, value) in [("hub_ms", json!(-1)), ("change", json!("../x")), ("new", json!("a")), ("error", json!("moved"))] {
            let mut v = r.to_json();
            v[key] = value;
            assert_eq!(ClockRefusal::from_json(&v), None, "{key}");
        }
    }

    #[test]
    fn the_words_name_the_minutes_and_neither_clock_as_wrong() {
        let c = learning_skills_store::open_in_memory().unwrap();
        let mut r = ClockReport { refused: true, ..Default::default() };
        r.saw(&c, 10_000_000, 10_000_000 + 61 * 60_000).unwrap();
        let words = r.message("the Mac").unwrap();
        assert!(words.contains("This device\u{2019}s clock and the Mac\u{2019}s differ by 61 minutes"), "{words}");
        r.refused = false;
        assert_eq!(r.message("the Mac"), None, "apart, but everything went");
        r.saw(&c, 10_000_000, 10_000_000 + 9 * 60_000).unwrap();
        assert_eq!(r.apart_min, None);
    }
}
