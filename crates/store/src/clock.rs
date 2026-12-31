//! Clocks that run ahead (docs/parked/design/hub-clock-check.md).
//!
//! The hub refuses a change stamped more than `MAX_AHEAD_MS` ahead of its
//! own time. So a device never follows another's clock past that
//! (`log::observe`), and one whose own clock ran ahead can put it right:
//! `restamp` gives its waiting changes new times, in every place the old
//! ones are kept, together.
//!
//! All of it is this device's own business: nothing here is sent.

use crate::change::{Change, Op};
use crate::hlc::{self, Hlc, MAX_AHEAD_MS};
use crate::log::{self, META_HLC};
use crate::{now_ms, read_meta_in, write_meta_in};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// How far the hub's clock is ahead of this device's, in milliseconds
/// (behind: negative), as last seen. Kept here only.
pub const META_HUB_AHEAD: &str = "sync.hub_ahead_ms";
/// Titles and places that lost here to ones that wait to go, and may
/// still win (`Later`). Kept here only.
const META_LATER: &str = "sync.later_clocks";

/// A `Date` header has whole seconds, and an answer takes a moment: a
/// difference that moved less than this isn't written again.
const SAME_MS: u64 = 2_000;

/// The hub said its time is `hub_ms` when this device's was `own_ms`.
pub fn saw_hub_time(conn: &Connection, hub_ms: u64, own_ms: u64) -> rusqlite::Result<()> {
    let ms = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    let ahead = ms(hub_ms).saturating_sub(ms(own_ms));
    if hub_ahead(conn).is_some_and(|was| was.abs_diff(ahead) <= SAME_MS) {
        return Ok(());
    }
    write_meta_in(conn, META_HUB_AHEAD, &ahead.to_string())
}

pub fn hub_ahead(conn: &Connection) -> Option<i64> {
    read_meta_in(conn, META_HUB_AHEAD)?.parse().ok()
}

/// Whether a clock at `wall_ms` is too far ahead to follow: past both
/// this device's time and the hub's, as last seen, by the limit. (By its
/// own time alone, a slow device's edits would sort before the ones it
/// had seen.)
pub(crate) fn too_far(conn: &Connection, wall_ms: u64) -> bool {
    let now = now_ms();
    if wall_ms <= now.saturating_add(MAX_AHEAD_MS) {
        return false;
    }
    let hub = now.saturating_add_signed(hub_ahead(conn).unwrap_or(0));
    wall_ms > now.max(hub).saturating_add(MAX_AHEAD_MS)
}

/// Titles and places that lost here to one of ours that hasn't gone yet:
/// replaced though their clock is later (one past the limit, that this
/// device's clock didn't follow), or whose clock may be the later one
/// once ours is put back (`restamp`). On every device the later one wins,
/// so it does here too once ours has gone (`learning_skills_sync` settles
/// it, and says so).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Later {
    /// Note or chat uid → the title that may win, and its clock.
    pub titles: BTreeMap<String, (String, String)>,
    /// Notes whose place the replay of moves decides again.
    pub places: BTreeSet<String>,
}

pub fn later(conn: &Connection) -> Later {
    read_meta_in(conn, META_LATER).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn set_later(conn: &Connection, l: &Later) -> rusqlite::Result<()> {
    if *l == Later::default() {
        return conn.execute("DELETE FROM meta WHERE key = ?", [META_LATER]).map(drop);
    }
    let json = serde_json::to_string(l).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    write_meta_in(conn, META_LATER, &json)
}

/// `title` (of note or chat `uid`, at clock `had`) was just replaced here
/// by one set at clock `new`. This device's own earlier title is no loss,
/// unless it went out while the clock ran ahead: `new` is put back, and
/// that one is then the later on every other device.
pub(crate) fn replaced_title(conn: &Connection, uid: &str, title: &str, had: &str, new: &str) -> rusqlite::Result<()> {
    let Some(h) = Hlc::parse(had) else { return Ok(()) };
    let went_ahead = || -> rusqlite::Result<bool> {
        let waits = "SELECT 1 FROM pending_changes WHERE uid = ? AND hlc = ? AND sent = 0 AND pushed = 0 AND kind IN ('created', 'renamed', 'chat_created', 'chat_renamed')";
        Ok(too_far(conn, h.wall_ms) && conn.query_row(waits, [uid, had], |_| Ok(())).optional()?.is_none())
    };
    if had > new || h.device != log::device_id(conn) || went_ahead()? { keep_title(conn, uid, title, had) } else { Ok(()) }
}

/// Another device's `title` for `uid`, at clock `hlc`, was passed over
/// for the one here: kept while ours waits (ours gone, its clock stands).
pub fn passed_over_title(conn: &Connection, uid: &str, title: &str, hlc: &str) -> rusqlite::Result<()> {
    if title_waits(conn, uid)? { keep_title(conn, uid, title, hlc) } else { Ok(()) }
}

/// A title of `uid` set here waits to go.
pub fn title_waits(conn: &Connection, uid: &str) -> rusqlite::Result<bool> {
    let sql = "SELECT 1 FROM pending_changes WHERE uid = ? AND pushed = 0 AND kind IN ('created', 'renamed', 'chat_renamed') LIMIT 1";
    conn.query_row(sql, [uid], |_| Ok(())).optional().map(|o| o.is_some())
}

pub(crate) fn keep_title(conn: &Connection, uid: &str, title: &str, hlc: &str) -> rusqlite::Result<()> {
    let mut l = later(conn);
    if l.titles.get(uid).is_none_or(|(_, had)| had.as_str() < hlc) {
        l.titles.insert(uid.into(), (title.into(), hlc.into()));
        set_later(conn, &l)?;
    }
    Ok(())
}

/// Note `uid` was just moved here over a place with a later clock. (One
/// with an earlier clock needs no note: every move is kept, and
/// `everywhere` has them replayed.)
pub fn keep_place(conn: &Connection, uid: &str) -> rusqlite::Result<()> {
    let mut l = later(conn);
    if l.places.insert(uid.into()) {
        set_later(conn, &l)?;
    }
    Ok(())
}

fn has_table(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?", [table], |_| Ok(())).optional().map(|o| o.is_some())
}

/// The newest clock kept here that's no later than `limit_ms`, whoever
/// made it. A clock given from now on must be after it: the same clock
/// twice would tie two changes.
fn newest_within(conn: &Connection, limit_ms: u64) -> rusqlite::Result<Option<Hlc>> {
    let mut places = vec![
        ("pending_changes", "hlc"),
        ("moves", "hlc"),
        ("note_sync", "title_hlc"),
        ("note_sync", "place_hlc"),
        ("note_sync", "deleted_hlc"),
        ("note_base", "hlc"),
        ("ai_marks", "hlc"),
    ];
    if crate::chat::chats_synced(conn) {
        places.extend([("chats", "title_hlc"), ("chat_lines", "hlc")]);
    }
    let before = format!("{:016}", limit_ms.saturating_add(1));
    // The fixed form only (`hlc::is_fixed`): as text, another could hide
    // the newest.
    let form = format!("{}.{}.?*", "[0-9]".repeat(16), "[0-9]".repeat(6));
    let mut newest: Option<Hlc> = None;
    for (table, column) in places {
        if !has_table(conn, table)? {
            continue;
        }
        let sql = format!("SELECT max({column}) FROM {table} WHERE {column} < ?1 AND {column} GLOB ?2");
        let h: Option<String> = conn.query_row(&sql, params![before, form], |r| r.get(0))?;
        newest = newest.max(h.as_deref().and_then(Hlc::parse));
    }
    // And the titles that lost here: ours, given a new time, still wins.
    for (_, h) in later(conn).titles.values() {
        newest = newest.max(Hlc::parse(h).filter(|h| h.wall_ms <= limit_ms));
    }
    Ok(newest)
}

/// This device's clock ran ahead of the hub's time `hub_ms`, and its own
/// wall clock agrees with the hub: put the clock back, and give every
/// change of ours that waits with a time the hub would refuse a new one.
/// Returns their ids.
///
/// Only changes the hub can't hold (`sent = 0`: the caller has unset it
/// for those the hub just said are new to it) and no other device can:
/// not one sent again for a hub that lost it (`restated`), unless it was
/// made for that, with an id and a time of its own (a body, a chat's
/// start or delete); and not one at another device's clock.
/// They keep their ids, and their order: new times are given in the order
/// of the old ones, all after every clock kept here within the limit, so
/// whatever won here still wins.
///
/// A chat's lines keep their clocks: the hub takes them as they are
/// (`hlc::fault_of`), and new lines go after them (`chat::line_clock`).
/// Run in the caller's transaction.
pub fn restamp(conn: &Connection, hub_ms: u64) -> rusqlite::Result<HashSet<String>> {
    let me = log::device_id(conn);
    let mine = |h: &str| Hlc::parse(h).is_none_or(|h| h.device == me);
    let mut waiting: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT hlc, change_id, kind FROM pending_changes
             WHERE pushed = 0 AND sent = 0
               AND (kind IN ('body', 'chat_created', 'chat_deleted') OR change_id NOT IN (SELECT change_id FROM restated))
             ORDER BY rowid",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    waiting.retain(|(h, _, kind)| hlc::fault_of(kind, h, hub_ms).is_some() && mine(h));
    waiting.sort_by(|a, b| hlc::as_stored(&a.0).cmp(hlc::as_stored(&b.0)));

    if read_meta_in(conn, META_HLC).is_none_or(|h| hlc::fault(&h, hub_ms).is_some()) {
        let now = Hlc { wall_ms: hub_ms, counter: 0, device: me.clone() };
        let floor = newest_within(conn, hub_ms.saturating_add(MAX_AHEAD_MS))?.map(|h| Hlc { device: me.clone(), ..h });
        write_meta_in(conn, META_HLC, &floor.map_or(now.clone(), |f| f.max(now)).to_string())?;
    }
    // From now on deletes made here have earlier times than an old
    // "Empty" may have hidden everything up to.
    crate::trash::pin_hidden(conn)?;
    let chats = crate::chat::chats_synced(conn);
    let mut done = HashSet::new();
    for (old, id, _) in waiting {
        let payload: String = conn.query_row("SELECT payload FROM pending_changes WHERE change_id = ?", [&id], |r| r.get(0))?;
        let Some(mut c) = Change::from_json(&payload) else { continue };
        c.hlc = log::tick(conn)?;
        conn.execute("UPDATE pending_changes SET hlc = ?, payload = ? WHERE change_id = ?", params![c.hlc, c.to_json(), id])?;
        everywhere(conn, &c, &old, chats)?;
        done.insert(id);
    }
    Ok(done)
}

/// Every other copy of change `c`'s clock, `old` until now.
fn everywhere(conn: &Connection, c: &Change, old: &str, chats: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE moves SET hlc = ? WHERE change_id = ?", params![c.hlc, c.id])?;
    conn.execute("UPDATE note_base SET hlc = ? WHERE change_id = ?", params![c.hlc, c.id])?;
    // Its title kept as one that went (`replaced_title`), while its push
    // hadn't reached the hub after all: it's put back with it.
    if let Op::NoteCreated { uid, .. } | Op::NoteRenamed { uid, .. } | Op::ChatRenamed { uid, .. } = &c.op {
        let mut l = later(conn);
        if let Some((_, h)) = l.titles.get_mut(uid)
            && h == old
        {
            *h = c.hlc.clone();
            set_later(conn, &l)?;
        }
    }
    match &c.op {
        Op::NoteCreated { uid, .. } | Op::NoteRenamed { uid, .. } | Op::NoteMoved { uid, .. } | Op::NoteDeleted { uid } => {
            for column in ["title_hlc", "place_hlc", "deleted_hlc"] {
                conn.execute(&format!("UPDATE note_sync SET {column} = ?1 WHERE uid = ?2 AND {column} = ?3"), params![c.hlc, uid, old])?;
            }
            if let Op::NoteMoved { .. } | Op::NoteCreated { .. } = c.op {
                // Another device's place past the limit may be the later
                // one now: the replay decides again.
                let mut l = later(conn);
                if l.places.insert(uid.clone()) {
                    set_later(conn, &l)?;
                }
            }
            crate::trash::hidden_at(conn, uid, old, &c.hlc)?;
        }
        Op::ChatRenamed { uid, .. } if chats => {
            conn.execute("UPDATE chats SET title_hlc = ?1 WHERE uid = ?2 AND title_hlc = ?3", params![c.hlc, uid, old])?;
        }
        Op::ChatLineAdded { uid, .. } if chats => {
            conn.execute("UPDATE chat_lines SET hlc = ?1 WHERE uid = ?2 AND hlc = ?3", params![c.hlc, uid, old])?;
        }
        Op::NoteAiAccessSet { mark, .. } => {
            conn.execute("UPDATE ai_marks SET hlc = ?1 WHERE mark_uid = ?2 AND hlc = ?3", params![c.hlc, mark, old])?;
        }
        _ => {}
    }
    Ok(())
}

/// The waiting changes the hub would still refuse after `restamp`, by its
/// time `hub_ms`: another device's clock, or a change sent again. They
/// stay here, and so does every later change of the same note or chat, so
/// nothing goes ahead of what it depends on. Returns them all, and how
/// many are kept for their own clock. One the hub may hold (`sent = 1`)
/// isn't among them: it goes, and the hub knows it by its id.
pub fn set_aside(conn: &Connection, hub_ms: u64) -> rusqlite::Result<(HashSet<String>, usize)> {
    let rows: Vec<(String, String, String, bool, String)> = conn
        .prepare("SELECT change_id, uid, hlc, sent, kind FROM pending_changes WHERE pushed = 0 ORDER BY rowid")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<Result<_, _>>()?;
    let (mut ids, mut uids, mut far) = (HashSet::new(), HashSet::new(), 0);
    for (id, uid, h, sent, kind) in rows {
        if !sent && hlc::fault_of(&kind, &h, hub_ms).is_some() {
            far += 1;
            uids.insert(uid.clone());
        }
        if uids.contains(&uid) {
            ids.insert(id);
        }
    }
    Ok((ids, far))
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
