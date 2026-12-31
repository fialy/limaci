//! The one-time number of each move this Mac makes, there
//! (`move_library`) or back (`go_back`): made here, and kept in the notes
//! file before the first request that carries it (account-gaps.md §2). The
//! server keeps what became of it, so a request that arrives late does
//! nothing.
//!
//! In `meta`, as `hub.try`: `{"there": …, "back": …, "back_cancelled": true,
//! "there_cancelled": …}`, each only while it's there. The last is the
//! number of the move there that Cancel was pressed for (owner,
//! 2026-12-29): the number, so that it never counts for a later move, made
//! by an older app too. Gone once the move has ended. Kept when the
//! person says the account is gone (`account_gone`), and it may not be:
//! moving there again then opens an account this Mac left frozen. An older
//! app takes no notice of it.

use learning_skills_store::{read_meta_in, write_meta_in};
use rusqlite::Connection;
use serde_json::{Map, Value, json};

pub const META_TRY: &str = "hub.try";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    There,
    Back,
}

impl Way {
    fn key(self) -> &'static str {
        match self {
            Way::There => "there",
            Way::Back => "back",
        }
    }

    fn cancelled(self) -> &'static str {
        match self {
            Way::There => THERE_CANCELLED,
            Way::Back => CANCELLED,
        }
    }
}

const CANCELLED: &str = "back_cancelled";
const THERE_CANCELLED: &str = "there_cancelled";

/// A new one: 32 random hex digits.
pub(crate) fn new() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("random bytes");
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn read(conn: &Connection) -> Map<String, Value> {
    read_meta_in(conn, META_TRY).and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn write(conn: &Connection, m: &Map<String, Value>) -> rusqlite::Result<()> {
    if m.is_empty() {
        return conn.execute("DELETE FROM meta WHERE key = ?", [META_TRY]).map(drop);
    }
    write_meta_in(conn, META_TRY, &Value::Object(m.clone()).to_string())
}

/// The number kept for this way, if any.
pub(crate) fn kept(conn: &Connection, way: Way) -> Option<String> {
    read(conn).get(way.key()).and_then(Value::as_str).map(str::to_string)
}

/// A new number for this way, kept in place of the one before.
pub(crate) fn renew(conn: &Connection, way: Way) -> rusqlite::Result<String> {
    let (n, mut m) = (new(), read(conn));
    m.insert(way.key().into(), json!(n));
    m.remove(way.cancelled());
    write(conn, &m)?;
    Ok(n)
}

/// The number kept, or a new one.
pub(crate) fn keep(conn: &Connection, way: Way) -> rusqlite::Result<String> {
    kept(conn, way).map_or_else(|| renew(conn, way), Ok)
}

/// This way's move has ended.
pub(crate) fn drop_it(conn: &Connection, way: Way) -> rusqlite::Result<()> {
    let mut m = read(conn);
    let had = m.remove(way.key()).is_some() | m.remove(way.cancelled()).is_some();
    if had { write(conn, &m) } else { Ok(()) }
}

/// A cancel of the way back is about to be sent: written first, as the
/// server may hear it at any time after. This Mac never goes on with that
/// number.
pub(crate) fn cancelling(conn: &Connection) -> rusqlite::Result<()> {
    let mut m = read(conn);
    m.insert(CANCELLED.into(), json!(true));
    write(conn, &m)
}

pub(crate) fn cancelled(conn: &Connection) -> bool {
    read(conn).get(CANCELLED).and_then(Value::as_bool) == Some(true)
}

/// Cancel was pressed for the move there that's under way.
pub(crate) fn cancel_there(conn: &Connection) -> rusqlite::Result<()> {
    let n = keep(conn, Way::There)?;
    let mut m = read(conn);
    m.insert(THERE_CANCELLED.into(), json!(n));
    write(conn, &m)
}

pub(crate) fn there_cancelled(conn: &Connection) -> bool {
    let m = read(conn);
    m.get(THERE_CANCELLED).and_then(Value::as_str).is_some_and(|n| m.get(Way::There.key()).and_then(Value::as_str) == Some(n))
}

/// It can't be cancelled any more, or this is another move.
pub(crate) fn not_cancelled_there(conn: &Connection) -> rusqlite::Result<()> {
    let mut m = read(conn);
    if m.remove(THERE_CANCELLED).is_some() { write(conn, &m) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_has_its_own_number_until_it_ended() {
        let c = learning_skills_store::open_in_memory().unwrap();
        assert_eq!((kept(&c, Way::There), kept(&c, Way::Back), cancelled(&c)), (None, None, false));
        let (there, back) = (keep(&c, Way::There).unwrap(), keep(&c, Way::Back).unwrap());
        assert!(there.len() == 32 && there != back);
        assert_eq!((keep(&c, Way::There).unwrap(), kept(&c, Way::Back)), (there.clone(), Some(back.clone())));
        cancelling(&c).unwrap();
        assert!(cancelled(&c));
        assert_ne!(renew(&c, Way::Back).unwrap(), back);
        assert!(!cancelled(&c), "a new one wasn't given up");
        drop_it(&c, Way::Back).unwrap();
        assert_eq!((kept(&c, Way::There), kept(&c, Way::Back)), (Some(there), None));
        drop_it(&c, Way::There).unwrap();
        assert_eq!(read_meta_in(&c, META_TRY), None, "nothing is left of them");
    }

    /// Cancel pressed for one move there says nothing of the next, also when
    /// an app that doesn't know the word ended the first and began another.
    #[test]
    fn a_cancel_there_counts_for_its_own_move() {
        let c = learning_skills_store::open_in_memory().unwrap();
        cancel_there(&c).unwrap();
        assert!(there_cancelled(&c) && !cancelled(&c));
        let n = kept(&c, Way::There).unwrap();
        cancel_there(&c).unwrap();
        assert_eq!(kept(&c, Way::There), Some(n.clone()), "pressed again: the same move");
        renew(&c, Way::There).unwrap();
        assert!(!there_cancelled(&c));
        cancel_there(&c).unwrap();
        drop_it(&c, Way::There).unwrap();
        assert_eq!(read_meta_in(&c, META_TRY), None, "nothing is left of it");
        // An older app: it reads its own words beside this one, takes the
        // number out when the move ends, and makes a new one.
        let older = |m: Value| write_meta_in(&c, META_TRY, &m.to_string()).unwrap();
        older(json!({ "there": n, "there_cancelled": n }));
        assert!(there_cancelled(&c) && kept(&c, Way::There) == Some(n.clone()));
        older(json!({ "there_cancelled": n }));
        assert!(!there_cancelled(&c));
        older(json!({ "there": new(), "there_cancelled": n }));
        assert!(!there_cancelled(&c));
        not_cancelled_there(&c).unwrap();
        assert!(!read_meta_in(&c, META_TRY).unwrap().contains("cancelled"));
    }
}
