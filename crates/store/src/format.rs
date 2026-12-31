//! The library file's format number: how an older Robora knows that a
//! newer one has saved these notes in a way it can't keep whole. It's
//! SQLite's own `user_version`, a number in the file's header, so it's
//! read before anything else and no table has to be understood first.

use rusqlite::{Connection, Error, ffi};

/// The newest format this build reads and writes without losing anything.
/// 0 is every library so far (SQLite's default, so nothing was written to
/// mark them).
///
/// Raise it by one, in the same build, for a change an older build would
/// damage: a new block kind or attribute, a column it would drop or empty.
/// Not for one it leaves alone (a new table). From then on, every build
/// that knows a lower number refuses the library (`NEWER`). docs/FORMAT.md
/// has the rule. A migration that itself makes the change marks the
/// library in its own transaction, after its backup.
pub const FORMAT: i64 = 0;

/// Why a newer build's library isn't opened, as the person reads it. The
/// iPhone knows the error by these words (`LibraryError.isNewer`).
pub const NEWER: &str = "These notes were saved by a newer version of Limaci. Update Limaci on this device to open them.";

fn number(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// Refuse a library of a newer format than `known`. Only reads.
pub(crate) fn check(conn: &Connection, known: i64) -> rusqlite::Result<()> {
    if number(conn)? > known {
        return Err(Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_CANTOPEN), Some(NEWER.into())));
    }
    Ok(())
}

/// Mark the library as `known`'s, if it's of an older format. `open_at` does
/// it before the caller gets the connection, so before any note is saved.
pub(crate) fn mark(conn: &Connection, known: i64) -> rusqlite::Result<()> {
    if number(conn)? < known {
        conn.pragma_update(None, "user_version", known)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
