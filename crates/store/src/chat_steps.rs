//! Which notes a chat's steps open, kept so they still do after a restart
//! (`chat_step_notes`). This device only: nothing here is logged, sent or
//! part of a chat's lines, and it holds notes' uids, never titles. Whether
//! a note may be shown is asked when it's drawn and at the click, not here.
//!
//! A row must never open another step's note. Older builds save chats
//! without knowing of this table: they may move a chat's lines, and the
//! uids they get back go by place (`chat::KEEP_UIDS`), so neither a line's
//! number nor its uid says enough. A step is found by its whole turn's
//! words (`key_of`) and its place in that turn; what can't be told apart
//! (two turns with the same words) or doesn't match has no row.

use crate::chat::{ChatLine, chats_synced, load_chat_lines_in};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::HashMap;
use std::ops::Range;

/// What one step opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepNotes {
    /// Its line, in the order the chat's lines are shown.
    pub line: usize,
    /// What a search or a list found; else the one note it was about.
    pub found: bool,
    /// The notes' uids, as they were at the call. Never by number: a
    /// deleted note's number (`cards.id`) goes to another note.
    pub notes: Vec<String>,
}

type Lines = [(Option<String>, ChatLine)];

/// The table, and what's lost in it gone. A failure is only said: the
/// library opens, and every chat with it, without what its steps open.
pub(crate) fn steps_schema(conn: &Connection) {
    if let Err(e) = steps_schema_in(conn) {
        eprintln!("what the chats' steps open: {}", crate::for_log(&e.to_string()));
    }
}

fn steps_schema_in(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS chat_step_notes (
           chat_id      INTEGER NOT NULL,
           chat_created INTEGER NOT NULL,
           chat_uid     TEXT,
           turn         TEXT NOT NULL,
           place        INTEGER NOT NULL,
           line_uid     TEXT,
           found        INTEGER NOT NULL,
           notes        TEXT NOT NULL,
           PRIMARY KEY (chat_id, turn, place)
         );",
    )?;
    forget_lost(conn)
}

/// Rows whose chat is gone, or whose number another chat has now (an older
/// build deletes a chat without them). Looked for first: a library is
/// opened often, and only a delete needs its lock.
fn forget_lost(conn: &Connection) -> rusqlite::Result<()> {
    let same = if chats_synced(conn) {
        "c.id = s.chat_id AND c.created = s.chat_created AND c.deleted = 0 AND (s.chat_uid IS NULL OR c.uid = s.chat_uid)"
    } else {
        "c.id = s.chat_id AND c.created = s.chat_created"
    };
    let lost: Vec<i64> = conn
        .prepare(&format!("SELECT rowid FROM chat_step_notes s WHERE NOT EXISTS (SELECT 1 FROM chats c WHERE {same})"))?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for row in lost {
        conn.execute("DELETE FROM chat_step_notes WHERE rowid = ?", [row])?;
    }
    Ok(())
}

/// `chat` is deleted. Its delete goes on if this fails: `forget_lost`
/// finds the rows later.
pub(crate) fn forget_deleted(conn: &Connection, chat: i64) {
    if let Err(e) = forget_in(conn, chat) {
        eprintln!("what a deleted chat's steps open: {}", crate::for_log(&e.to_string()));
    }
}

fn forget_in(conn: &Connection, chat: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM chat_step_notes WHERE chat_id = ?", [chat]).map(drop)
}

fn is_step(l: &ChatLine) -> bool {
    l.kind == "system" && l.text.starts_with("\u{2192} ")
}

/// The chat's turns: each message with all up to the next.
fn turns(lines: &Lines) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, (_, l)) in lines.iter().enumerate() {
        match out.last_mut() {
            Some(t) if l.kind != "user" => t.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// A turn's words as one short code.
fn key_of(turn: &Lines) -> String {
    let mut all = Vec::new();
    for (_, l) in turn {
        for part in [&l.kind, &l.text] {
            all.extend((part.len() as u64).to_le_bytes());
            all.extend(part.as_bytes());
        }
    }
    crate::assets::sha256_hex(&all)
}

/// The chat as its rows know it: when it was made, and its uid.
fn chat_of(conn: &Connection, chat: i64) -> rusqlite::Result<Option<(i64, Option<String>)>> {
    let sql = if chats_synced(conn) { "SELECT created, uid FROM chats WHERE id = ?" } else { "SELECT created, NULL FROM chats WHERE id = ?" };
    conn.query_row(sql, [chat], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

/// One row: the chat (made, uid), then turn, place, line uid, found, notes.
type Row = ((i64, Option<String>), String, i64, Option<String>, bool, String);

fn rows_of(conn: &Connection, chat: i64) -> rusqlite::Result<Vec<Row>> {
    conn.prepare("SELECT chat_created, chat_uid, turn, place, line_uid, found, notes FROM chat_step_notes WHERE chat_id = ? ORDER BY turn, place")?
        .query_map([chat], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
        .collect()
}

/// Where one step stands in its saved chat, for what's kept of it apart
/// from the chat (the app's own Undo file): the chat, the step's turn by
/// its words, and its place there. It holds no words, only their code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepPlace {
    pub created: i64,
    pub chat_uid: Option<String>,
    pub turn: String,
    pub place: i64,
    pub line_uid: Option<String>,
}

/// Each step of saved chat `chat` by its line in `lines`, as
/// `step_notes_in` knows them: a turn whose words another one has too has
/// none, as neither can be told from the other.
pub fn step_places_in(conn: &Connection, chat: i64, lines: &Lines) -> rusqlite::Result<HashMap<usize, StepPlace>> {
    let Some((created, chat_uid)) = chat_of(conn, chat)? else { return Ok(HashMap::new()) };
    let turns = turns(lines);
    let keys: Vec<String> = turns.iter().map(|t| key_of(&lines[t.clone()])).collect();
    let mut out = HashMap::new();
    for (turn, key) in turns.iter().zip(&keys).filter(|(_, k)| keys.iter().filter(|x| x == k).count() == 1) {
        for line in turn.clone().filter(|&i| is_step(&lines[i].1)) {
            out.insert(line, StepPlace { created, chat_uid: chat_uid.clone(), turn: key.clone(), place: (line - turn.start) as i64, line_uid: lines[line].0.clone() });
        }
    }
    Ok(out)
}

/// Keep what `chat`'s steps open, in place of what was kept before: all of
/// them, after the chat itself was saved. `uids`: its lines' as that save
/// gave them (none before chats sync), as another device's lines may
/// stand between them by now.
pub fn save_step_notes_in(conn: &mut Connection, chat: i64, uids: &[Option<String>], steps: &[StepNotes]) -> rusqlite::Result<()> {
    if steps.is_empty() && rows_of(conn, chat)?.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some(of) = chat_of(&tx, chat)? else { return Ok(()) };
    let lines = load_chat_lines_in(&tx, chat)?;
    // Worked out once, not for every step: a long chat is saved often.
    let turns = turns(&lines);
    let keys: Vec<String> = turns.iter().map(|t| key_of(&lines[t.clone()])).collect();
    let mut with_words: HashMap<&str, usize> = HashMap::new();
    for k in &keys {
        *with_words.entry(k).or_default() += 1;
    }
    let mut line_of: HashMap<&str, usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        if let Some(uid) = &l.0 {
            line_of.entry(uid).or_insert(i);
        }
    }
    let mut rows: Vec<Row> = Vec::new();
    for s in steps {
        let at = match uids.get(s.line).and_then(|u| u.as_ref()) {
            Some(uid) => line_of.get(uid.as_str()).copied(),
            None => Some(s.line),
        };
        let Some(at) = at.filter(|&i| lines.get(i).is_some_and(|l| is_step(&l.1))) else { continue };
        // The turns are the whole chat, in order.
        let n = turns.partition_point(|t| t.end <= at);
        let (turn, key) = (&turns[n], &keys[n]);
        // Another turn has the same words.
        if with_words[key.as_str()] > 1 {
            continue;
        }
        rows.push((of.clone(), key.clone(), (at - turn.start) as i64, lines[at].0.clone(), s.found, serde_json::json!(s.notes).to_string()));
    }
    rows.sort();
    if rows_of(&tx, chat)? == rows {
        return Ok(());
    }
    forget_in(&tx, chat)?;
    for ((created, uid), turn, place, line_uid, found, notes) in rows {
        tx.execute(
            "INSERT OR REPLACE INTO chat_step_notes(chat_id, chat_created, chat_uid, turn, place, line_uid, found, notes) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![chat, created, uid, turn, place, line_uid, found, notes],
        )?;
    }
    tx.commit()
}

/// What the steps of `chat` open, by their place in `lines` (as
/// `load_chat_lines_in` gave them). A row whose chat, turn or line isn't
/// surely the one it was kept for says nothing. Its notes may be gone or
/// locked by now: that's asked when they're drawn.
pub fn step_notes_in(conn: &Connection, chat: i64, lines: &Lines) -> rusqlite::Result<Vec<StepNotes>> {
    let rows = rows_of(conn, chat)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let Some((created, uid)) = chat_of(conn, chat)? else { return Ok(Vec::new()) };
    let turns = turns(lines);
    let keys: Vec<String> = turns.iter().map(|t| key_of(&lines[t.clone()])).collect();
    let mut out = Vec::new();
    for ((made, chat_uid), key, place, line_uid, found, notes) in rows {
        if made != created || chat_uid.is_some() && chat_uid != uid {
            continue;
        }
        let mut same = keys.iter().zip(&turns).filter(|k| *k.0 == key);
        let (Some((_, turn)), None) = (same.next(), same.next()) else { continue };
        let line = turn.start + place as usize;
        let Some((now, l)) = lines.get(line).filter(|_| turn.contains(&line)) else { continue };
        if !is_step(l) || line_uid.is_some() && line_uid != *now {
            continue;
        }
        let Ok(notes) = serde_json::from_str::<Vec<String>>(&notes) else { continue };
        out.push(StepNotes { line, found, notes });
    }
    out.sort_by_key(|s| s.line);
    Ok(out)
}

#[cfg(test)]
#[path = "chat_steps_tests.rs"]
mod tests;
