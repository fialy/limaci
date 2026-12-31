//! An account's library going back to this Mac's own hub (back-to-wifi.md
//! §1), on the Mac's side. The network is the caller's (`net::go_back`);
//! here is the copy it makes, and the switch.
//!
//! The account's log goes into a table of its own, `hub_back`, and only
//! once it's whole and checked does it become the hub's, in one
//! transaction with the hub opening again. The table is also what says how
//! far it is: there while the Mac's hub is closed, it's being copied; there
//! once it's open, the server is still to be told.

use crate::moving::{self, Digest, Row, State};
use rusqlite::{Connection, OptionalExtension, params};

const USER: &str = "local";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The account has the library; its log is being copied.
    Copying,
    /// This hub takes changes; the server doesn't know yet.
    Switched,
}

pub fn under_way(conn: &Connection) -> rusqlite::Result<Option<Way>> {
    let there = conn.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'hub_back'", [], |_| Ok(())).optional()?.is_some();
    Ok(match (there, moving::state(conn)?.0) {
        (false, _) => None,
        (true, State::Serving) => Some(Way::Switched),
        (true, _) => Some(Way::Copying),
    })
}

/// Begin, or go on. The hub is closed already: the account has the library.
pub fn begin(conn: &Connection) -> rusqlite::Result<()> {
    learning_skills_store::in_tx(conn, || {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS hub_back (seq INTEGER PRIMARY KEY, change_id TEXT NOT NULL, uid TEXT NOT NULL, payload TEXT NOT NULL, created_at INTEGER NOT NULL)")
    })
}

/// Given up, or told: nothing of it is left. The hub stays as it is.
pub fn end(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("DROP TABLE IF EXISTS hub_back")
}

/// The copy isn't the account's: made again from its start.
pub fn again(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM hub_back", []).map(|_| ())
}

/// The last seq copied; 0 for none.
pub fn last(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT coalesce(max(seq), 0) FROM hub_back", [], |r| r.get(0))
}

pub fn add(conn: &Connection, rows: &[Row]) -> rusqlite::Result<()> {
    learning_skills_store::in_tx(conn, || {
        let mut st = conn.prepare_cached("INSERT INTO hub_back(seq, change_id, uid, payload, created_at) VALUES (?, ?, ?, ?, ?)")?;
        for r in rows {
            st.execute(params![r.seq, r.change_id, r.uid, r.payload, r.created_at])?;
        }
        Ok(())
    })
}

/// The copy's digest, as `moving::digest` of the log it was made from.
/// `revs`: by uid.
pub fn digest(conn: &Connection, revs: &[(String, i64)]) -> rusqlite::Result<Digest> {
    let mut d = moving::Digester::default();
    let mut st = conn.prepare("SELECT seq, change_id, uid, payload FROM hub_back ORDER BY seq")?;
    let mut read = st.query([])?;
    while let Some(r) = read.next()? {
        d.row(r)?;
    }
    for (uid, rev) in revs {
        d.rev(uid, *rev);
    }
    Ok(d.done())
}

/// The copy is the hub's log now, and the hub takes changes. In the
/// caller's transaction. `true`: everything the old log here had is in it.
pub fn switch(conn: &Connection, library: &str, revs: &[(String, i64)]) -> rusqlite::Result<bool> {
    let lacks: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM hub_log WHERE user_id = ? AND library_id = ? AND change_id NOT IN (SELECT change_id FROM hub_back))",
        [USER, library],
        |r| r.get(0),
    )?;
    conn.execute_batch("DROP TRIGGER IF EXISTS hub_log_closed")?;
    for table in ["hub_log", "hub_revs"] {
        conn.execute(&format!("DELETE FROM {table} WHERE user_id = ? AND library_id = ?"), [USER, library])?;
    }
    let mut after = 0;
    loop {
        let rows: Vec<Row> = conn
            .prepare_cached("SELECT seq, change_id, uid, payload, created_at FROM hub_back WHERE seq > ? ORDER BY seq LIMIT 500")?
            .query_map([after], |r| Ok(Row { seq: r.get(0)?, change_id: r.get(1)?, uid: r.get(2)?, payload: r.get(3)?, created_at: r.get(4)? }))?
            .collect::<Result<_, _>>()?;
        let Some(end) = rows.last() else { break };
        after = end.seq;
        moving::put_rows(conn, USER, library, &rows)?;
    }
    moving::put_revs(conn, USER, library, revs)?;
    moving::open_after_account(conn)?;
    again(conn)?;
    Ok(!lacks)
}
