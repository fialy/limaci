//! The Mac's hub while its library moves to an account (server.md §3.4).
//!
//! **At any moment exactly one hub takes changes for a library.** So the
//! Mac's hub is closed before anything is copied, and stays closed once
//! the account's copy is live. Which it is, is kept in the notes file:
//! `hub.state` (`moving` or `moved`; nothing: it serves), `hub.moved_to`
//! (the server's address, never a token), and a trigger on `hub_log` that
//! refuses new rows, so a Robora from before this can't take any either.

use learning_skills_store::{read_meta_in, write_meta_in};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest as _, Sha256};

pub const META_STATE: &str = "hub.state";
pub const META_MOVED_TO: &str = "hub.moved_to";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It takes changes: the usual.
    Serving,
    /// Closed, its log being copied to the account.
    Moving,
    /// The account has the library.
    Moved,
}

fn has_meta(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta'", [], |_| Ok(())).optional().map(|o| o.is_some())
}

/// The hub's state, and where the library goes or went. A word this build
/// doesn't know counts as moved: closed is the safe side.
pub fn state(conn: &Connection) -> rusqlite::Result<(State, String)> {
    // A server's hub file has no `meta`.
    if !has_meta(conn)? {
        return Ok((State::Serving, String::new()));
    }
    let word = |key: &str| conn.query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get::<_, String>(0)).optional();
    let state = match word(META_STATE)?.as_deref() {
        None | Some("serving") => State::Serving,
        Some("moving") => State::Moving,
        Some(_) => State::Moved,
    };
    Ok((state, word(META_MOVED_TO)?.unwrap_or_default()))
}

/// Close the hub: from here on it takes no change, and `to` (the server's
/// address) is where its library goes. Again while it's moving: the same,
/// with the address given now. `false`: it has moved already.
pub fn close(conn: &Connection, to: &str) -> rusqlite::Result<bool> {
    let mut closed = false;
    learning_skills_store::in_tx(conn, || {
        if state(conn)?.0 == State::Moved {
            return Ok(());
        }
        write_meta_in(conn, META_STATE, "moving")?;
        write_meta_in(conn, META_MOVED_TO, to)?;
        conn.execute_batch(
            "CREATE TRIGGER IF NOT EXISTS hub_log_closed BEFORE INSERT ON hub_log
             BEGIN SELECT RAISE(ABORT, 'this library moved to an account'); END",
        )?;
        closed = true;
        Ok(())
    })?;
    Ok(closed)
}

/// The account's copy is checked and live: the library is there now. Only
/// from `moving`: `false` if the hub was opened again.
pub fn moved(conn: &Connection) -> rusqlite::Result<bool> {
    let mut now = false;
    learning_skills_store::in_tx(conn, || {
        now = state(conn)?.0 != State::Serving;
        if now { write_meta_in(conn, META_STATE, "moved") } else { Ok(()) }
    })?;
    Ok(now)
}

/// The move was given up before the account's copy was live: the hub takes
/// changes again. Only from `moving`; `false` otherwise.
pub fn open_again(conn: &Connection) -> rusqlite::Result<bool> {
    let mut opened = false;
    learning_skills_store::in_tx(conn, || {
        if state(conn)?.0 != State::Moving {
            return Ok(());
        }
        conn.execute_batch("DROP TRIGGER IF EXISTS hub_log_closed")?;
        conn.execute("DELETE FROM meta WHERE key IN (?, ?)", params![META_STATE, META_MOVED_TO])?;
        opened = true;
        Ok(())
    })?;
    Ok(opened)
}

/// The account it moved to, or was moving to, is gone: this hub takes
/// changes again. `false` if it does already. In the caller's transaction, with the start over
/// that goes with it (`net::move_library::account_gone`): never by itself,
/// nor on a guess, as two hubs would take changes.
pub fn open_after_account(conn: &Connection) -> rusqlite::Result<bool> {
    if state(conn)?.0 == State::Serving {
        return Ok(false);
    }
    conn.execute_batch("DROP TRIGGER IF EXISTS hub_log_closed")?;
    conn.execute("DELETE FROM meta WHERE key IN (?, ?)", params![META_STATE, META_MOVED_TO])?;
    Ok(true)
}

/// The library `conn`'s device is part of, for the caller that moves it.
pub fn library(conn: &Connection) -> Option<String> {
    read_meta_in(conn, learning_skills_store::log::META_LIBRARY_ID).filter(|l| !l.is_empty())
}

/// One row of the log, as it's copied: everything but the fingerprint,
/// which each side works out itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub seq: i64,
    pub change_id: String,
    pub uid: String,
    pub payload: String,
    pub created_at: i64,
}

/// The log's rows after `after`, in order: at most `limit`, and no more
/// than `max_bytes` of payload, but always the first.
pub fn rows(conn: &Connection, user: &str, library: &str, after: i64, limit: usize, max_bytes: usize) -> rusqlite::Result<Vec<Row>> {
    let mut st = conn.prepare("SELECT seq, change_id, uid, payload, created_at FROM hub_log WHERE user_id = ? AND library_id = ? AND seq > ? ORDER BY seq LIMIT ?")?;
    let mut read = st.query(params![user, library, after, limit as i64])?;
    let (mut out, mut bytes) = (Vec::new(), 0);
    while let Some(r) = read.next()? {
        let row = Row { seq: r.get(0)?, change_id: r.get(1)?, uid: r.get(2)?, payload: r.get(3)?, created_at: r.get(4)? };
        bytes += row.payload.len();
        if !out.is_empty() && bytes > max_bytes {
            break;
        }
        out.push(row);
    }
    Ok(out)
}

/// The notes' versions after uid `after`, by uid, at most `limit`.
pub fn revs(conn: &Connection, user: &str, library: &str, after: &str, limit: usize) -> rusqlite::Result<Vec<(String, i64)>> {
    conn.prepare("SELECT uid, rev FROM hub_revs WHERE user_id = ? AND library_id = ? AND uid > ? ORDER BY uid LIMIT ?")?
        .query_map(params![user, library, after, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// What both sides compare before a copy goes live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Digest {
    /// Rows in the log.
    pub count: i64,
    /// SHA-256 over every row in seq order: seq, change id, uid, payload.
    pub rows: String,
    /// SHA-256 over every note's version, by uid.
    pub revs: String,
}

/// The whole log and the versions of `library`, read a row at a time.
pub fn digest(conn: &Connection, user: &str, library: &str) -> rusqlite::Result<Digest> {
    let mut d = Digester::default();
    let mut st = conn.prepare("SELECT seq, change_id, uid, payload FROM hub_log WHERE user_id = ? AND library_id = ? ORDER BY seq")?;
    let mut read = st.query([user, library])?;
    while let Some(r) = read.next()? {
        d.row(r)?;
    }
    let mut st = conn.prepare("SELECT uid, rev FROM hub_revs WHERE user_id = ? AND library_id = ? ORDER BY uid")?;
    let mut read = st.query([user, library])?;
    while let Some(r) = read.next()? {
        d.rev(r.get_ref(0)?.as_str()?, r.get(1)?);
    }
    Ok(d.done())
}

/// `digest`, a row at a time.
#[derive(Default)]
pub(crate) struct Digester {
    count: i64,
    rows: Sha256,
    revs: Sha256,
}

impl Digester {
    fn text(h: &mut Sha256, s: &str) {
        h.update((s.len() as u64).to_be_bytes());
        h.update(s.as_bytes());
    }

    /// `r`: seq, change id, uid, payload.
    pub(crate) fn row(&mut self, r: &rusqlite::Row) -> rusqlite::Result<()> {
        self.rows.update(r.get::<_, i64>(0)?.to_be_bytes());
        for i in 1..4 {
            Self::text(&mut self.rows, r.get_ref(i)?.as_str()?);
        }
        self.count += 1;
        Ok(())
    }

    pub(crate) fn rev(&mut self, uid: &str, rev: i64) {
        Self::text(&mut self.revs, uid);
        self.revs.update(rev.to_be_bytes());
    }

    pub(crate) fn done(self) -> Digest {
        let hex = |h: Sha256| h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Digest { count: self.count, rows: hex(self.rows), revs: hex(self.revs) }
    }
}

/// The highest seq and version taken: far above any real one, with all
/// the room above it the log's own counting needs.
const MAX_NUMBER: i64 = 1 << 53;

/// Whether a row that came over the network can go into a log: every device
/// can read past it, and it's the change it says it is. One from a newer
/// build is taken, as by any hub: devices wait there until they're updated.
/// Its clock isn't held to this one's time: the hub it's from took it
/// before that check.
pub fn sound(r: &Row) -> bool {
    use learning_skills_store::change::{Change, Parsed};
    (1..=MAX_NUMBER).contains(&r.seq)
        && learning_skills_sync::valid_change_id(&r.change_id)
        && r.uid.len() <= 256
        && match Change::parse(&r.payload) {
            Parsed::Known(c) => c.id == r.change_id && (r.uid.is_empty() || c.uid == r.uid) && !learning_skills_sync::apply::unreadable(&c),
            Parsed::Unknown(_) => serde_json::from_str::<serde_json::Value>(&r.payload).is_ok_and(|v| v.get("id").and_then(serde_json::Value::as_str) == Some(&r.change_id)),
            Parsed::Bad => false,
        }
}

pub fn sound_rev(uid: &str, rev: i64) -> bool {
    !uid.is_empty() && uid.len() <= 256 && (0..=MAX_NUMBER).contains(&rev)
}

/// Copied rows into another hub's log, at the same seqs, each with the
/// fingerprint it has there too (the chain of ids is the same). They must
/// follow what's there: the caller checked. In the caller's transaction.
pub fn put_rows(conn: &Connection, user: &str, library: &str, rows: &[Row]) -> rusqlite::Result<()> {
    let mut fp: String = conn
        .query_row("SELECT fp FROM hub_log WHERE user_id = ? AND library_id = ? ORDER BY seq DESC LIMIT 1", [user, library], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten()
        .unwrap_or_default();
    let mut st = conn.prepare_cached("INSERT INTO hub_log(seq, change_id, user_id, library_id, uid, payload, created_at, fp) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")?;
    for r in rows {
        fp = crate::fingerprint(&fp, &r.change_id);
        st.execute(params![r.seq, r.change_id, user, library, r.uid, r.payload, r.created_at, fp])?;
    }
    Ok(())
}

/// Copied versions. Again: the same.
pub fn put_revs(conn: &Connection, user: &str, library: &str, revs: &[(String, i64)]) -> rusqlite::Result<()> {
    let mut st = conn.prepare_cached(
        "INSERT INTO hub_revs(user_id, library_id, uid, rev) VALUES (?, ?, ?, ?)
         ON CONFLICT(user_id, library_id, uid) DO UPDATE SET rev = excluded.rev",
    )?;
    for (uid, rev) in revs {
        st.execute(params![user, library, uid, rev])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Connection {
        let conn = learning_skills_store::open_in_memory().unwrap();
        learning_skills_store::log::enable_sync(&conn, Some("lib")).unwrap();
        crate::SqliteStorage::with_connection(conn).unwrap().conn
    }

    /// Everything this module leaves: its meta, and its trigger.
    fn marks(conn: &Connection) -> Vec<(String, String)> {
        conn.prepare("SELECT key, value FROM meta WHERE key IN ('hub.state', 'hub.moved_to') UNION ALL SELECT name, sql FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'hub_log' ORDER BY 1")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?.replace("IF NOT EXISTS ", ""))))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// `net/tests/moved_library.rs` opens a library with these very marks.
    #[test]
    fn the_marks_are_the_ones_a_move_leaves() {
        let (ours, theirs) = (library(), library());
        assert!(marks(&ours).is_empty());
        assert!(close(&ours, "https://sync.example").unwrap());
        assert!(moved(&ours).unwrap());
        theirs.execute_batch(include_str!("../../net/tests/data/moved-library.sql")).unwrap();
        assert_eq!(marks(&ours), marks(&theirs));
        assert_eq!(marks(&ours).len(), 3);
    }

    #[test]
    fn a_closed_log_takes_nothing_until_its_opened_again() {
        let conn = library();
        let add = |seq: i64| put_rows(&conn, "local", "lib", &[Row { seq, change_id: format!("c{seq}"), uid: "u".into(), payload: "{}".into(), created_at: 1 }]);
        add(1).unwrap();
        close(&conn, "a").unwrap();
        assert!(add(2).is_err());
        assert!(close(&conn, "b").unwrap(), "again, while it moves");
        assert_eq!(state(&conn).unwrap(), (State::Moving, "b".into()));
        assert!(open_again(&conn).unwrap());
        assert!(marks(&conn).is_empty());
        assert!(!moved(&conn).unwrap(), "given up: not moved");
        assert!(marks(&conn).is_empty());
        add(2).unwrap();
        close(&conn, "a").unwrap();
        assert!(moved(&conn).unwrap());
        assert!(!open_again(&conn).unwrap() && !close(&conn, "b").unwrap(), "moved is moved");
        assert!(add(3).is_err());
        // A word from a later version: closed too.
        write_meta_in(&conn, META_STATE, "something new").unwrap();
        assert_eq!(state(&conn).unwrap().0, State::Moved);
    }
}
