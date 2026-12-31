//! Deleted notes on the Mac (trash.md §7 A and C): Undo right after a
//! delete, and the Deleted Notes list at the foot of the sidebar. Behind a switch,
//! on unless `meta` `trash.on` = `0`.
//!
//! A restore is the store's (`learning_skills_store::trash::restore`): the
//! note and the ones deleted with it come back with their uids, slugs and
//! block ids, and go to sync as a `NoteCreated` and a `NoteBodySet` each.
//! Nothing about the wire or the stored format changes. The Mac's change
//! log is always on (`persistence::open`), so every delete leaves a
//! tombstone to restore from.

use crate::persistence;

/// The switch: `1` turns the Undo and the list on.
pub const SWITCH: &str = "trash.on";

/// How long Undo is offered after a delete.
pub const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// On unless turned off: only `trash.on` = `0` hides Deleted Notes (the
/// owner's yes; 1094 left it off, as nothing set it).
pub fn on() -> bool {
    persistence::read_meta(SWITCH).as_deref() != Some("0")
}

/// "Deleted “A”.", or "Deleted “A” and the 3 notes under it."
pub fn deleted_line(title: &str, under: usize) -> String {
    let title = if title.trim().is_empty() { "Untitled" } else { title.trim() };
    match under {
        0 => format!("Deleted \u{201C}{title}\u{201D}."),
        1 => format!("Deleted \u{201C}{title}\u{201D} and the note under it."),
        n => format!("Deleted \u{201C}{title}\u{201D} and the {n} notes under it."),
    }
}

/// A saved note's uid.
pub fn uid_of(id: learning_skills_core::DocId) -> Option<String> {
    let conn = persistence::open().ok()?;
    conn.query_row("SELECT uid FROM cards WHERE id = ?1", [id.0 as i64], |r| r.get::<_, Option<String>>(0)).ok().flatten()
}

/// Brings back the deleted note `uid` and those deleted with it, in one
/// transaction. The uids brought back, parents first; or the reason, in
/// plain words.
#[cfg(test)]
pub fn restore(uid: &str) -> Result<Vec<String>, String> {
    restore_all(&[uid.to_string()])
}

/// `uids` and those deleted with each, in one transaction: all or none.
/// One of several that isn't in the trash any more is passed over.
pub fn restore_all(uids: &[String]) -> Result<Vec<String>, String> {
    bring_back(uids, learning_skills_store::trash::restore)
}

/// Only `uid`: the notes under it stay deleted.
pub fn restore_alone(uid: &str) -> Result<Vec<String>, String> {
    bring_back(&[uid.to_string()], learning_skills_store::trash::restore_alone)
}

type Restore = fn(&rusqlite::Connection, &str, u64) -> Result<Vec<String>, learning_skills_store::trash::RestoreError>;

fn bring_back(uids: &[String], restore: Restore) -> Result<Vec<String>, String> {
    use learning_skills_store::trash::RestoreError;
    let mut conn = persistence::open().map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    // Put back under a locked note: what the AI read of it is cut, as a
    // move there would.
    let before = crate::ai_lock::before_in(&tx);
    let done = (|| {
        let (mut back, mut gone) = (Vec::new(), None);
        for uid in uids {
            match restore(&tx, uid, now_ms()) {
                Ok(b) => back.extend(b),
                Err(e @ RestoreError::NotTrashed) => gone = Some(e),
                Err(e) => return Err(e.to_string()),
            }
        }
        if let Some(e) = gone.filter(|_| back.is_empty()) {
            return Err(e.to_string());
        }
        crate::ai_lock::cut_if_newly_locked_in(&tx, &before, &back).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(back)
    })();
    crate::ai_lock::settle_after_save(done.is_ok());
    done
}

/// Whether the note `uid` is in the library.
pub fn is_here(conn: &rusqlite::Connection, uid: &str) -> bool {
    conn.query_row("SELECT 1 FROM cards WHERE uid = ?1", [uid], |_| Ok(())).is_ok()
}

/// Whether `restore` would bring `uid` back now, still deleted by the
/// delete `gone` (its clock) and no later one, or it's back already.
/// (Not with Deleted Notes off: a note deleted then is gone for good.)
pub fn can_come_back(conn: &rusqlite::Connection, uid: &str, gone: Option<&str>) -> bool {
    let on = learning_skills_store::read_meta_in(conn, SWITCH).as_deref() != Some("0");
    on && (is_here(conn, uid) || gone.is_some() && learning_skills_store::trash::deleted_at(conn, uid).ok().flatten().as_deref() == gone && learning_skills_store::trash::restorable(conn, uid, now_ms()).unwrap_or(false))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub use learning_skills_store::trash::{Row, rows_of};

/// Deleted Notes as it stands now; empty if the library can't be read.
pub fn rows() -> Vec<Row> {
    let Ok(conn) = persistence::open() else { return Vec::new() };
    learning_skills_store::trash::trashed(&conn, now_ms()).map(|all| rows_of(&all)).unwrap_or_default()
}

/// Every delete the rows stand for, as "Empty" is to be shown them.
pub fn shown(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter().flat_map(|r| r.shown.iter().cloned()).collect()
}

/// "Empty": the notes `shown` aren't listed any more; if the list holds
/// anything else now, nothing is hidden (`Emptied::Changed`). Only on this
/// Mac; nothing is sent and no text is removed (`EMPTY_TRASH_DETAIL`).
pub fn empty(shown: &[(String, String)]) -> Result<learning_skills_store::trash::Emptied, String> {
    let conn = persistence::open().map_err(|e| e.to_string())?;
    learning_skills_store::trash::empty(&conn, shown).map_err(|e| e.to_string())
}

/// Tests' clean start: hide what's listed now.
#[cfg(test)]
pub fn empty_all_for_tests() {
    empty(&shown(&rows())).unwrap();
}

/// A row's second line: "3 notes under it · 2 hours ago".
pub fn row_line(row: &Row, now_ms: u64) -> String {
    let ago = ago(now_ms.saturating_sub(row.deleted_ms) / 1000);
    match row.under {
        0 => ago,
        1 => format!("1 note under it \u{00B7} {ago}"),
        n => format!("{n} notes under it \u{00B7} {ago}"),
    }
}

fn ago(s: u64) -> String {
    match s {
        0..60 => "just now".into(),
        60..120 => "a minute ago".into(),
        120..3600 => format!("{} minutes ago", s / 60),
        3600..7200 => "an hour ago".into(),
        7200..86400 => format!("{} hours ago", s / 3600),
        86400..172800 => "yesterday".into(),
        _ => format!("{} days ago", s / 86400),
    }
}
