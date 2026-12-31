//! `ai-undo.db`: the AI journal's entries (`ai_journal`), kept beside
//! the library so the panel's Undo and Undo All work after a quit or a
//! crash (ai-undo-survives-restart.md). A file of its own, not a table in
//! `library.db`: the library's format and the sync never see it, and the
//! library's backups don't carry it. On this Mac only: never synced, and
//! marked to be left out of Time Machine and iCloud backups. No AI tool,
//! prompt or context reads it.
//!
//! Kept: the last 200 entries, at most 30 days, at most 50 MB, the
//! oldest first. An entry is written right after the library's save
//! commits, so a crash between them loses that one entry's Undo (as
//! today), and never makes an Undo for an edit that didn't land.

use crate::ai_journal::{Entry, Place, Redo, Touched};
use learning_skills_core::{DocId, Document, RichText};
use learning_skills_store::chat_steps::StepPlace;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const FILE: &str = "ai-undo.db";
/// The format this build writes; a newer one isn't read.
const VERSION: i64 = 1;
pub const KEEP: usize = 200;
pub const KEEP_SECS: i64 = 30 * 24 * 3600;
pub const KEEP_BYTES: i64 = 50 * 1024 * 1024;
/// Said once when the file can't be read.
/// A newer version's file, left as it is: said once at launch.
pub const NEWER: &str = "The AI\u{2019}s Undo list was saved by a newer version of Limaci, so it\u{2019}s left as it is; earlier AI changes can\u{2019}t be undone from the panel in this version.";

pub const UNREADABLE: &str = "The AI\u{2019}s Undo list couldn\u{2019}t be read; earlier AI changes can\u{2019}t be undone from the panel.";
/// After an entry made by `--mcp-server`, in the list.
/// Settings › Privacy: what the file keeps, and where it never goes.
pub const PRIVACY_LINE: &str = "The AI\u{2019}s Undo list keeps the text of notes the AI changed, on this Mac only, for up to 30 days or its last 200 changes. It\u{2019}s never synced or backed up, and the AI can\u{2019}t read it. A list that couldn\u{2019}t be read is kept aside next to the library until you remove it.";

pub const WHILE_CLOSED: &str = " while Limaci was closed";
/// An entry's note that was deleted for good: its text is gone from the
/// file, and it can't be undone for that note.
pub const GONE_FOR_GOOD: &str = "a note that was deleted for good";

/// The file beside the library.
pub fn path() -> PathBuf {
    crate::persistence::db_path().with_file_name(FILE)
}

/// Open (or make) the file at `p`: WAL and a busy wait, as for the
/// library, since the app and `--mcp-server` both write it. A newer
/// version's file is an error, never rewritten.
pub fn open_at(p: &Path) -> Result<Connection, String> {
    let fresh = !p.exists();
    let conn = Connection::open(p).map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?;
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if v > VERSION {
        return Err(format!("made by a newer version (format {v})"));
    }
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA secure_delete = ON;
         CREATE TABLE IF NOT EXISTS entries (
           id      INTEGER PRIMARY KEY,
           turn    INTEGER,
           at      INTEGER NOT NULL,
           what    TEXT NOT NULL,
           undone  INTEGER NOT NULL,
           outcome TEXT,
           closed  INTEGER NOT NULL DEFAULT 0,
           notes   TEXT NOT NULL,
           bytes   INTEGER NOT NULL,
           redo    TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS chat_steps (
           chat_id      INTEGER NOT NULL,
           chat_created INTEGER NOT NULL,
           chat_uid     TEXT,
           turn         TEXT NOT NULL,
           place        INTEGER NOT NULL,
           line_uid     TEXT,
           entry        INTEGER NOT NULL,
           at           INTEGER NOT NULL,
           PRIMARY KEY (chat_id, turn, place)
         );
         PRAGMA user_version = 1;",
    )
    .map_err(|e| e.to_string())?;
    add_redo(&conn).map_err(|e| e.to_string())?;
    if fresh {
        exclude_from_backups(p);
    }
    Ok(conn)
}

/// A file from before Redo gets its column: `redo`, the notes as they were
/// around an entry's Undo (`Redo`), '' when there are none. The format's
/// number stays: an older Limaci reads and writes the other columns by
/// name and never looks at it (`drop_stale_redo` for what that leaves).
fn add_redo(conn: &Connection) -> rusqlite::Result<()> {
    let has = |c: &Connection| c.prepare("SELECT 1 FROM pragma_table_info('entries') WHERE name = 'redo'")?.exists([]);
    if has(conn)? {
        return Ok(());
    }
    match conn.execute_batch("ALTER TABLE entries ADD COLUMN redo TEXT NOT NULL DEFAULT '';") {
        // (The app and `--mcp-server` may both be opening it.)
        Err(_) if has(conn)? => Ok(()),
        done => done,
    }
}

/// An older Limaci doesn't know `redo`: a note deleted for good there left
/// `notes`, and its text here has to go too. At launch.
fn drop_stale_redo(conn: &Connection) -> Result<(), String> {
    let rows: Vec<(i64, String, String)> = conn
        .prepare("SELECT id, notes, redo FROM entries WHERE redo != ''")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
        .map_err(|e| e.to_string())?;
    let mut dropped = false;
    for (id, notes, redo) in rows {
        let ids = |s: &str| -> Vec<u64> { serde_json::from_str::<Value>(s).ok().and_then(|v| Some(v.as_array()?.iter().filter_map(|t| t["id"].as_u64()).collect())).unwrap_or_default() };
        let kept = ids(&notes);
        if ids(&redo).iter().any(|n| !kept.contains(n)) {
            conn.execute("UPDATE entries SET redo = '', bytes = ? WHERE id = ?", params![notes.len() as i64, id]).map_err(|e| e.to_string())?;
            dropped = true;
        }
    }
    if dropped {
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The mark Time Machine and iCloud read to leave a file out
/// (`NSURLIsExcludedFromBackupKey` sets the same attribute).
pub const BACKUP_MARK: &str = "com.apple.metadata:com_apple_backup_excludeItem";

/// The backup mark on `p`; a failure is only said.
pub fn exclude_from_backups(p: &Path) {
    use std::os::unix::ffi::OsStrExt;
    // A binary property list holding the string "com.apple.backupd".
    const VALUE: &[u8] = b"bplist00_\x10\x11com.apple.backupd\x08\x00\x00\x00\x00\x00\x00\x01\x01\x00\x00\x00\x00\x00\x00\x00\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x1c";
    let (Ok(path), Ok(name)) = (std::ffi::CString::new(p.as_os_str().as_bytes()), std::ffi::CString::new(BACKUP_MARK)) else { return };
    // SAFETY: both strings are NUL-terminated and live for the call.
    let r = unsafe { libc::setxattr(path.as_ptr(), name.as_ptr(), VALUE.as_ptr().cast(), VALUE.len(), 0, 0) };
    if r != 0 {
        eprintln!("learning-skills-app: the AI's Undo list couldn't be marked to stay out of backups: {}", std::io::Error::last_os_error());
    }
}

/// Tests only: whether `p` has the backup mark.
#[cfg(test)]
pub fn excluded_from_backups(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let (Ok(path), Ok(name)) = (std::ffi::CString::new(p.as_os_str().as_bytes()), std::ffi::CString::new(BACKUP_MARK)) else { return false };
    // SAFETY: a size query; no buffer is written.
    unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0, 0, 0) > 0 }
}

fn title_json(t: &RichText) -> Value {
    json!({ "text": t.text, "runs": learning_skills_store::block_row::runs_to_json(&t.runs) })
}

fn title_of(v: &Value) -> Option<RichText> {
    let text = v["text"].as_str()?.to_string();
    let runs = learning_skills_store::block_row::runs_from_json(v["runs"].as_str()?, text.len());
    Some(RichText { text, runs })
}

fn doc_json(d: &Document) -> Value {
    json!({
        "title": title_json(&d.title),
        "icon": d.icon,
        "cover": d.cover,
        "rows": learning_skills_store::rows_of(&d.blocks),
        "created": d.created_at,
        "modified": d.modified_at,
    })
}

fn doc_of(v: &Value) -> Option<Document> {
    let rows: Vec<learning_skills_store::BlockRow> = serde_json::from_value(v["rows"].clone()).ok()?;
    Some(Document {
        title: title_of(&v["title"])?,
        icon: v["icon"].as_str().map(str::to_string),
        cover: v["cover"].as_str().map(str::to_string),
        blocks: learning_skills_store::blocks_from_rows(rows),
        created_at: v["created"].as_i64()?,
        modified_at: v["modified"].as_i64()?,
    })
}

fn place_json(p: Option<Place>) -> Value {
    p.map_or(Value::Null, |(parent, i)| json!([parent.map(|d| d.0), i]))
}

fn place_of(v: &Value) -> Option<Option<Place>> {
    if v.is_null() {
        return Some(None);
    }
    let a = v.as_array()?;
    let parent = if a.first()?.is_null() { None } else { Some(DocId(a[0].as_u64()?)) };
    Some(Some((parent, a.get(1)?.as_u64()? as usize)))
}

/// One touched note, with its uid (`uids`): an Empty finds it by that,
/// since a deleted note's id is gone from the library.
fn touched_json(t: &Touched, uid: Option<&str>) -> Value {
    json!({
        "id": t.id.0,
        "uid": uid,
        "before": t.before.as_ref().map(doc_json),
        "after": t.after.as_ref().map(doc_json),
        "place_before": place_json(t.place_before),
        "place_after": place_json(t.place_after),
    })
}

fn touched_of(v: &Value) -> Option<Touched> {
    let doc = |k: &str| if v[k].is_null() { Some(None) } else { doc_of(&v[k]).map(Some) };
    Some(Touched {
        id: DocId(v["id"].as_u64()?),
        before: doc("before")?,
        after: doc("after")?,
        place_before: place_of(&v["place_before"])?,
        place_after: place_of(&v["place_after"])?,
    })
}

fn redo_json(redo: &[Redo]) -> String {
    if redo.is_empty() {
        return String::new();
    }
    let one = |r: &Redo| {
        let mut v = touched_json(&r.note, Some(&r.uid));
        v["under"] = json!(r.under);
        v["gone"] = json!(r.gone);
        v
    };
    Value::Array(redo.iter().map(one).collect()).to_string()
}

/// What `redo_json` wrote; one that can't be read is no Redo.
fn redo_of(s: &str) -> Vec<Redo> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(s) else { return Vec::new() };
    list.iter().map(|v| Some(Redo { uid: v["uid"].as_str()?.to_string(), note: touched_of(v)?, under: serde_json::from_value(v["under"].clone()).ok()?, gone: v["gone"].as_str().map(str::to_string) })).collect::<Option<Vec<_>>>().unwrap_or_default()
}

/// Note `id`'s uid in the library, if it has one.
pub(crate) fn uid_in(lib: &Connection, id: DocId) -> Option<String> {
    lib.query_row("SELECT uid FROM cards WHERE id = ?", [id.0 as i64], |r| r.get::<_, String>(0)).ok().filter(|u| !u.is_empty())
}

/// Entry `e` written (or written again), then the file pruned. `lib`:
/// the library, for the notes' uids. `closed`: made by `--mcp-server`.
pub fn save_in(conn: &Connection, lib: &Connection, e: &Entry, closed: bool, now: i64) -> Result<(), String> {
    // (One its Undo removed isn't in the library: Redo has its uid.)
    let uid = |id: DocId| e.redo.iter().find(|r| r.note.id == id).map(|r| r.uid.clone()).or_else(|| uid_in(lib, id));
    let notes = Value::Array(e.notes.iter().map(|t| touched_json(t, uid(t.id).as_deref())).collect()).to_string();
    let redo = redo_json(&e.redo);
    conn.execute(
        "INSERT INTO entries(id, turn, at, what, undone, outcome, closed, notes, bytes, redo) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET what = excluded.what, undone = excluded.undone, outcome = excluded.outcome, notes = excluded.notes, bytes = excluded.bytes, redo = excluded.redo",
        params![e.id as i64, e.turn.map(|t| t as i64), e.at, e.what, e.undone, e.outcome, closed, notes, (notes.len() + redo.len()) as i64, redo],
    )
    .map_err(|e| e.to_string())?;
    prune_in(conn, now)
}

/// An entry made by `--mcp-server` while the app was closed: given the
/// id after the file's largest (the app's next launch starts after it),
/// and no chat turn.
pub fn save_closed_in(conn: &Connection, lib: &Connection, mut e: Entry, now: i64) -> Result<u64, String> {
    let last: i64 = conn.query_row("SELECT coalesce(max(id), 0) FROM entries", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    e.id = last as u64 + 1;
    e.turn = None;
    save_in(conn, lib, &e, true, now)?;
    Ok(e.id)
}

/// Which entry each step of a saved chat made (its line, the entry's id),
/// so the step still has its Undo when the chat is opened again. `places`:
/// the chat's steps as they stand now (`step_places_in`); what's kept for
/// a turn that isn't there as it was goes. No words are kept, and a row
/// goes with its entry (`prune_in`).
pub fn save_steps_in(conn: &mut Connection, chat: i64, places: &HashMap<usize, StepPlace>, made: &[(usize, u64)]) -> Result<(), String> {
    let mut run = || -> rusqlite::Result<()> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let turns: HashSet<&str> = places.values().map(|p| p.turn.as_str()).collect();
        let kept: Vec<String> = tx.prepare("SELECT DISTINCT turn FROM chat_steps WHERE chat_id = ?")?.query_map([chat], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for turn in kept.iter().filter(|t| !turns.contains(t.as_str())) {
            tx.execute("DELETE FROM chat_steps WHERE chat_id = ? AND turn = ?", params![chat, turn])?;
        }
        for (line, entry) in made {
            let Some(p) = places.get(line) else { continue };
            // (An entry that wasn't saved has none: its change isn't either.)
            tx.execute(
                "INSERT OR REPLACE INTO chat_steps(chat_id, chat_created, chat_uid, turn, place, line_uid, entry, at)
                 SELECT ?, ?, ?, ?, ?, ?, id, at FROM entries WHERE id = ?",
                params![chat, p.created, p.chat_uid, p.turn, p.place, p.line_uid, *entry as i64],
            )?;
        }
        tx.commit()
    };
    run().map_err(|e| e.to_string())
}

/// The chats whose steps made something that's still kept.
pub fn chats_in(conn: &Connection) -> Result<HashSet<i64>, String> {
    conn.prepare("SELECT DISTINCT chat_id FROM chat_steps")
        .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| e.to_string())
}

/// The entries the steps of `chat` made, by their line now. Only a step
/// that's surely the one it was kept for has one, and only while that
/// very entry (its id and its time: ids start again after an empty list)
/// is in the file.
pub fn steps_in(conn: &Connection, chat: i64, places: &HashMap<usize, StepPlace>) -> Result<HashMap<usize, u64>, String> {
    type Row = (StepPlace, u64);
    let rows: Vec<Row> = conn
        .prepare("SELECT s.chat_created, s.chat_uid, s.turn, s.place, s.line_uid, s.entry FROM chat_steps s JOIN entries e ON e.id = s.entry AND e.at = s.at WHERE s.chat_id = ?")
        .and_then(|mut q| {
            q.query_map([chat], |r| Ok((StepPlace { created: r.get(0)?, chat_uid: r.get(1)?, turn: r.get(2)?, place: r.get(3)?, line_uid: r.get(4)? }, r.get::<_, i64>(5)? as u64)))?.collect()
        })
        .map_err(|e| e.to_string())?;
    let same = |kept: &StepPlace, now: &StepPlace| {
        (kept.created, &kept.turn, kept.place) == (now.created, &now.turn, now.place)
            && (kept.chat_uid.is_none() || kept.chat_uid == now.chat_uid)
            && (kept.line_uid.is_none() || kept.line_uid == now.line_uid)
    };
    Ok(places.iter().filter_map(|(&line, now)| Some((line, rows.iter().find(|r| same(&r.0, now))?.1))).collect())
}

/// Entry `e`'s undone, outcome and Redo, and its notes' places, as they
/// changed; then the file pruned, since Redo's copies count.
pub fn set_state_in(conn: &Connection, e: &Entry, now: i64) -> Result<(), String> {
    use rusqlite::OptionalExtension;
    let id = e.id as i64;
    let notes: Option<String> = conn.query_row("SELECT notes FROM entries WHERE id = ?", [id], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    let Some(mut notes) = notes else { return Ok(()) };
    if let Ok(Value::Array(mut list)) = serde_json::from_str::<Value>(&notes) {
        for t in &mut list {
            if let Some(now) = e.notes.iter().find(|n| t["id"].as_u64() == Some(n.id.0)) {
                t["place_before"] = place_json(now.place_before);
                t["place_after"] = place_json(now.place_after);
            }
        }
        notes = Value::Array(list).to_string();
    }
    let redo = redo_json(&e.redo);
    conn.execute(
        "UPDATE entries SET undone = ?, outcome = ?, notes = ?, redo = ?, bytes = ? WHERE id = ?",
        params![e.undone, e.outcome, notes, redo, (notes.len() + redo.len()) as i64, id],
    )
    .map_err(|e| e.to_string())?;
    prune_in(conn, now)
}

/// Note `uid` is back with the id `new`, in all its copies. The entries
/// that had it in their notes, with the id it had there.
pub fn renumber_in(conn: &Connection, uid: &str, new: DocId) -> Result<Vec<(u64, DocId)>, String> {
    let rows: Vec<(i64, String, String)> = conn
        .prepare("SELECT id, notes, redo FROM entries")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (id, notes, redo) in rows {
        let again = |s: &str| -> Option<(String, DocId)> {
            let Ok(Value::Array(mut list)) = serde_json::from_str::<Value>(s) else { return None };
            let mut old = None;
            for t in list.iter_mut().filter(|t| t["uid"].as_str() == Some(uid)) {
                old = t["id"].as_u64().filter(|&n| n != new.0).map(DocId).or(old);
                t["id"] = json!(new.0);
            }
            Some((Value::Array(list).to_string(), old?))
        };
        let (n, r) = (again(&notes), again(&redo));
        out.extend(n.as_ref().map(|n| (id as u64, n.1)));
        if n.is_some() || r.is_some() {
            let (notes, redo) = (n.map_or(notes, |n| n.0), r.map_or(redo, |r| r.0));
            conn.execute("UPDATE entries SET notes = ?, redo = ?, bytes = ? WHERE id = ?", params![notes, redo, (notes.len() + redo.len()) as i64, id]).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

/// The last `KEEP`, none older than `KEEP_SECS`, and the oldest out until
/// the rest is under `KEEP_BYTES`.
pub fn prune_in(conn: &Connection, now: i64) -> Result<(), String> {
    let run = || -> rusqlite::Result<usize> {
        let mut gone = conn.execute("DELETE FROM entries WHERE id NOT IN (SELECT id FROM entries ORDER BY id DESC LIMIT ?)", [KEEP as i64])?;
        gone += conn.execute("DELETE FROM entries WHERE at < ?", [now - KEEP_SECS])?;
        loop {
            let total: i64 = conn.query_row("SELECT coalesce(sum(bytes), 0) FROM entries", [], |r| r.get(0))?;
            if total <= KEEP_BYTES {
                conn.execute("DELETE FROM chat_steps WHERE NOT EXISTS (SELECT 1 FROM entries e WHERE e.id = chat_steps.entry AND e.at = chat_steps.at)", [])?;
                return Ok(gone);
            }
            gone += conn.execute("DELETE FROM entries WHERE id = (SELECT min(id) FROM entries)", [])?;
        }
    };
    // Something pruned: its text out of the write-ahead log too, as for
    // a strip (`secure_delete` clears only the file's own pages).
    if run().map_err(|e| e.to_string())? > 0 {
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Every entry in the file, oldest first; one made while the app was
/// closed says so. `None` from a row that can't be read: the whole file
/// is unreadable then (`load_at`).
pub fn read_in(conn: &Connection) -> Result<Vec<Entry>, String> {
    let mut stmt = conn.prepare("SELECT id, turn, at, what, undone, outcome, closed, notes, redo FROM entries ORDER BY id").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, bool>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (id, turn, at, what, undone, outcome, closed, notes, redo) = row.map_err(|e| e.to_string())?;
        let notes: Value = serde_json::from_str(&notes).map_err(|e| e.to_string())?;
        let notes = notes.as_array().ok_or("an entry's notes aren't a list")?.iter().map(touched_of).collect::<Option<Vec<_>>>().ok_or("an entry's note can't be read")?;
        let what = if closed { format!("{what}{WHILE_CLOSED}") } else { what };
        out.push(Entry { id: id as u64, what, at, notes, undone, outcome, redo: redo_of(&redo), turn: turn.map(|t| t as u64) });
    }
    Ok(out)
}

/// What a launch read: the entries, or the line to say once because the
/// file couldn't be read (it's set aside, and an empty one starts).
pub enum Loaded {
    Entries(Vec<Entry>),
    SetAside(PathBuf),
    /// Made by a newer version: left as it is, and not written this
    /// session.
    Newer,
}

/// The file at `p`, read at launch. Unreadable (damaged, newer): set
/// aside under a dated name, never removed, and the list starts empty.
/// `library.db` is never touched.
pub fn load_at(p: &Path) -> Loaded {
    if !p.exists() {
        return Loaded::Entries(Vec::new());
    }
    // A newer version's: left in place, so that version keeps its list.
    // Read without writing (no WAL set up, no table made).
    let version = Connection::open_with_flags(p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)));
    if version.is_ok_and(|v| v > VERSION) {
        return Loaded::Newer;
    }
    match open_at(p).and_then(|c| drop_stale_redo(&c).and_then(|()| read_in(&c))) {
        Ok(entries) => Loaded::Entries(entries),
        Err(e) => {
            eprintln!("learning-skills-app: the AI's Undo list couldn't be read: {e}");
            let aside = p.with_file_name(format!("{FILE}.unreadable-{}", crate::persistence::now()));
            for (from, to) in [(p.to_path_buf(), aside.clone()), (side(p, "-wal"), side(&aside, "-wal")), (side(p, "-shm"), side(&aside, "-shm"))] {
                if from.exists() && std::fs::rename(&from, &to).is_err() {
                    eprintln!("learning-skills-app: {} couldn't be set aside", from.display());
                }
            }
            Loaded::SetAside(aside)
        }
    }
}

fn side(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// The notes with uids `uids` were deleted for good: every entry that
/// touched one loses that note's text, in the file, and reads that a
/// note was deleted for good. The ids it had, for the list in memory.
pub fn strip_in(conn: &Connection, uids: &[String]) -> Result<Vec<(u64, DocId)>, String> {
    let mut stripped = Vec::new();
    let rows: Vec<(i64, String, String, String)> = conn
        .prepare("SELECT id, what, notes, redo FROM entries")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect())
        .map_err(|e| e.to_string())?;
    let mut any = false;
    for (id, what, notes, redo) in rows {
        let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&notes) else { continue };
        let (gone, kept): (Vec<Value>, Vec<Value>) = list.into_iter().partition(|t| t["uid"].as_str().is_some_and(|u| uids.iter().any(|x| x == u)));
        // Redo's copies of it too.
        let mut left = redo_of(&redo);
        let had = left.len();
        left.retain(|r| !uids.contains(&r.uid));
        if gone.is_empty() && left.len() == had {
            continue;
        }
        any = true;
        stripped.extend(gone.iter().filter_map(|t| t["id"].as_u64()).map(|n| (id as u64, DocId(n))));
        let what = if gone.is_empty() { what } else { gone_words(&what, kept.is_empty()) };
        let (notes, redo) = (Value::Array(kept).to_string(), redo_json(&left));
        conn.execute("UPDATE entries SET what = ?, notes = ?, bytes = ?, redo = ? WHERE id = ?", params![what, notes, (notes.len() + redo.len()) as i64, redo, id]).map_err(|e| e.to_string())?;
    }
    // The old text out of the write-ahead log too (`secure_delete`
    // zeroes it in the file's own pages).
    if any {
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").map_err(|e| e.to_string())?;
    }
    Ok(stripped)
}

/// The uids the file has for notes `ids` (this Mac's ids), from the
/// entries that touched them: for notes already gone from `cards`.
pub fn uids_of_in(conn: &Connection, ids: &[DocId]) -> Result<Vec<String>, String> {
    let lists: Vec<String> = conn
        .prepare("SELECT notes FROM entries")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| e.to_string())?;
    let mut out: Vec<String> = Vec::new();
    for notes in lists {
        let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&notes) else { continue };
        for t in list {
            if let (Some(id), Some(uid)) = (t["id"].as_u64(), t["uid"].as_str())
                && ids.contains(&DocId(id))
                && !out.iter().any(|u| u == uid)
            {
                out.push(uid.to_string());
            }
        }
    }
    Ok(out)
}

/// An entry's words once one of its notes was deleted for good.
pub fn gone_words(what: &str, nothing_left: bool) -> String {
    if what.ends_with(&format!("({GONE_FOR_GOOD})")) || what == format!("Changed {GONE_FOR_GOOD}") {
        return what.to_string();
    }
    if nothing_left { format!("Changed {GONE_FOR_GOOD}") } else { format!("{what} ({GONE_FOR_GOOD})") }
}

#[cfg(test)]
#[path = "ai_undo_file_tests.rs"]
mod tests;
