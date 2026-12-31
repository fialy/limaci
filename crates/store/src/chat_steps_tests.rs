//! A chat's steps still open their notes after a restart, and never
//! another's: whatever an older build did to the chat meanwhile.

use super::*;
use crate::chat::*;

fn plain() -> Connection {
    let conn = crate::open_in_memory().unwrap();
    chat_schema(&conn).unwrap();
    conn
}

fn synced() -> Connection {
    let conn = plain();
    migrate_chat_sync(&conn).unwrap();
    conn
}

/// A note's uid.
fn note(n: i64) -> String {
    format!("note-uid-{n}")
}

fn l(kind: &str, text: &str) -> ChatLine {
    ChatLine::new(kind, text)
}

/// One turn: a question, a read, an answer.
fn turn(q: &str, a: &str) -> [ChatLine; 3] {
    [l("user", q), l("system", "\u{2192} read_note"), l("assistant", a)]
}

fn one(line: usize, note: &str) -> StepNotes {
    StepNotes { line, found: false, notes: vec![note.into()] }
}

/// Save as this build does: the chat, then its steps.
fn save(conn: &mut Connection, id: Option<i64>, lines: &[ChatLine], steps: &[StepNotes]) -> i64 {
    let (id, uids) = if chats_synced(conn) {
        let had: Vec<Option<String>> = id.map(|id| load_chat_lines_in(conn, id).unwrap().into_iter().map(|l| l.0).collect()).unwrap_or_default();
        let with: Vec<_> = lines.iter().enumerate().map(|(i, l)| (had.get(i).cloned().flatten(), l.clone())).collect();
        let (id, uids) = save_and_send_chat_in(conn, id, "SYNC TEST chat", &with, &[], 1, &Sending { open_from: None, providers: &[] }).unwrap();
        (id, uids.into_iter().map(Some).collect())
    } else {
        (save_chat_in(conn, id, "SYNC TEST chat", lines, 1).unwrap(), Vec::new())
    };
    save_step_notes_in(conn, id, &uids, steps).unwrap();
    id
}

/// An older build's save (481): every line deleted and written again.
fn save_481(conn: &mut Connection, id: i64, lines: &[ChatLine]) {
    let tx = conn.transaction().unwrap();
    tx.execute("DELETE FROM chat_lines WHERE chat_id = ?", [id]).unwrap();
    for (seq, l) in lines.iter().enumerate() {
        tx.execute("INSERT INTO chat_lines(chat_id, seq, kind, text) VALUES (?, ?, ?, ?)", params![id, seq as i64, l.kind, l.text]).unwrap();
    }
    tx.commit().unwrap();
}

/// The library opened again, and the chat shown.
fn again(conn: &Connection, id: i64) -> Vec<StepNotes> {
    chat_schema(conn).unwrap();
    if chats_synced(conn) {
        migrate_chat_sync(conn).unwrap();
    }
    step_notes_in(conn, id, &load_chat_lines_in(conn, id).unwrap()).unwrap()
}

fn count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM chat_step_notes", [], |r| r.get(0)).unwrap()
}

/// All of `table`, as text.
fn dump(conn: &Connection, table: &str) -> Vec<String> {
    let mut q = conn.prepare(&format!("SELECT * FROM {table} ORDER BY rowid")).unwrap();
    let n = q.column_count();
    q.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap().map(|r| r.unwrap()).collect()
}

#[test]
fn steps_open_their_notes_after_a_restart() {
    for mut conn in [plain(), synced()] {
        let (a, b) = (note(1), note(2));
        let lines = [&turn("one", "x")[..], &[l("user", "two"), l("system", "\u{2192} search"), l("system", "\u{2192} search"), l("assistant", "y")]].concat();
        let steps = [one(1, &a), StepNotes { line: 4, found: true, notes: vec![b.clone(), a.clone()] }, StepNotes { line: 5, found: true, notes: vec![] }];
        let id = save(&mut conn, None, &lines, &steps);
        assert_eq!(again(&conn, id), steps);
        // The chat goes on: the earlier ones stay.
        let more = [&lines[..], &turn("three", "z")].concat();
        let steps = [&steps[..], &[one(8, &b)]].concat();
        assert_eq!(save(&mut conn, Some(id), &more, &steps), id);
        assert_eq!(again(&conn, id), steps);
    }
}

/// The chat, its lines and the change log are byte for byte what they
/// were, and nothing about it is queued, not even when
/// this device sends all its chats again.
#[test]
fn it_stays_out_of_the_chat_and_the_log() {
    let mut conn = synced();
    let a = note(1);
    let id = save(&mut conn, None, &turn("one", "x"), &[]);
    let before = ["chats", "chat_lines", "pending_changes", "meta"].map(|t| dump(&conn, t));
    let uids: Vec<_> = load_chat_lines_in(&conn, id).unwrap().into_iter().map(|l| l.0).collect();
    save_step_notes_in(&mut conn, id, &uids, &[one(1, &a)]).unwrap();
    assert_eq!(count(&conn), 1);
    assert_eq!(["chats", "chat_lines", "pending_changes", "meta"].map(|t| dump(&conn, t)), before);
    restate_in(&conn).unwrap();
    assert!(!dump(&conn, "pending_changes").iter().any(|c| c.contains("note-uid") || c.contains("step_notes")));
}

/// An older build wrote the lines in other places: the same "→ read_note"
/// is another step now, though it stands where the old one stood (and, on
/// a synced library, was given its uid).
#[test]
fn an_older_build_moving_lines_never_opens_another_note() {
    for mut conn in [plain(), synced()] {
        let (a, b) = (note(1), note(2));
        let (first, second) = (turn("one", "x"), turn("two", "y"));
        let id = save(&mut conn, None, &[&first[..], &second[..]].concat(), &[one(1, &a), one(4, &b)]);
        save_481(&mut conn, id, &second);
        let got = again(&conn, id);
        assert!(got.is_empty() || got == [one(1, &b)], "line 1 is the second question's now: {got:?}");
        assert!(!got.contains(&one(1, &a)));
    }
}

/// Untouched lines keep what they open, also saved by an older build.
#[test]
fn an_older_build_saving_the_same_lines_changes_nothing() {
    for mut conn in [plain(), synced()] {
        let a = note(1);
        let lines = turn("one", "x");
        let id = save(&mut conn, None, &lines, &[one(1, &a)]);
        save_481(&mut conn, id, &[&lines[..], &turn("two", "y")].concat());
        assert_eq!(again(&conn, id), [one(1, &a)]);
    }
}

/// The same question, tool and answer twice: which is which couldn't be
/// told once one is gone, so neither is kept.
#[test]
fn two_turns_with_the_same_words_open_nothing() {
    for mut conn in [plain(), synced()] {
        let (a, b) = (note(1), note(2));
        let t = turn("again", "Done.");
        let id = save(&mut conn, None, &t, &[one(1, &a)]);
        assert_eq!(again(&conn, id), [one(1, &a)]);
        save(&mut conn, Some(id), &[&t[..], &t].concat(), &[one(1, &a), one(4, &b)]);
        assert_eq!(again(&conn, id), []);
        save_481(&mut conn, id, &t);
        assert_eq!(again(&conn, id), []);
        // An older build made the second one: the first's row isn't sure
        // any more.
        save(&mut conn, Some(id), &t, &[one(1, &a)]);
        save_481(&mut conn, id, &[&t[..], &t].concat());
        assert_eq!(again(&conn, id), []);
    }
}

/// A line with another uid is another line, whatever it says.
#[test]
fn another_lines_uid_opens_nothing() {
    let mut conn = synced();
    let a = note(1);
    let id = save(&mut conn, None, &turn("one", "x"), &[one(1, &a)]);
    conn.execute("UPDATE chat_lines SET uid = 'other' WHERE chat_id = ? AND seq = 1", [id]).unwrap();
    assert_eq!(again(&conn, id), []);
}

/// Deleted here, the rows go with the chat. Deleted by an older build,
/// they go when the library is opened, and the chat that has its number
/// by then opens nothing of it, even with the same words.
#[test]
fn a_deleted_chat_leaves_nothing() {
    for mut conn in [plain(), synced()] {
        let a = note(1);
        let id = save(&mut conn, None, &turn("one", "x"), &[one(1, &a)]);
        delete_chat_in(&mut conn, id).unwrap();
        assert_eq!(count(&conn), 0, "with the chat");
    }
    let mut conn = plain();
    let a = note(1);
    let gone = |conn: &Connection, id: i64| {
        conn.execute("DELETE FROM chat_lines WHERE chat_id = ?", [id]).unwrap();
        conn.execute("DELETE FROM chats WHERE id = ?", [id]).unwrap();
    };
    let id = save(&mut conn, None, &turn("one", "x"), &[one(1, &a)]);
    gone(&conn, id);
    chat_schema(&conn).unwrap();
    assert_eq!(count(&conn), 0, "at the next open");
    let id = save(&mut conn, None, &turn("one", "x"), &[one(1, &a)]);
    gone(&conn, id);
    assert_eq!(save_chat_in(&mut conn, None, "SYNC TEST new", &turn("one", "x"), 99).unwrap(), id, "its number again");
    // (Shown before the next open, too.)
    assert_eq!(step_notes_in(&conn, id, &load_chat_lines_in(&conn, id).unwrap()).unwrap(), []);
    chat_schema(&conn).unwrap();
    assert_eq!(count(&conn), 0);
}

/// The table can't be used (here: another thing has its name): the library
/// still opens, and chats are saved, shown and deleted as ever.
#[test]
fn a_broken_table_never_stops_the_chats() {
    let mut conn = plain();
    conn.execute_batch("DROP TABLE chat_step_notes; CREATE VIEW chat_step_notes AS SELECT 1 AS other;").unwrap();
    chat_schema(&conn).unwrap();
    let id = save_chat_in(&mut conn, None, "SYNC TEST chat", &turn("one", "x"), 1).unwrap();
    assert!(save_step_notes_in(&mut conn, id, &[], &[one(1, "a")]).is_err());
    let lines = load_chat_lines_in(&conn, id).unwrap();
    assert_eq!(lines.len(), 3);
    assert!(step_notes_in(&conn, id, &lines).is_err());
    delete_chat_in(&mut conn, id).unwrap();
    assert!(list_chats_in(&conn).unwrap().is_empty());
}

/// A chat deleted on another device goes from here at the next open.
#[test]
fn a_chat_deleted_elsewhere_leaves_nothing() {
    let mut conn = synced();
    let a = note(1);
    let id = save(&mut conn, None, &turn("one", "x"), &[one(1, &a)]);
    conn.execute("UPDATE chats SET deleted = 1 WHERE id = ?", [id]).unwrap();
    chat_schema(&conn).unwrap();
    assert_eq!(count(&conn), 0);
}

/// Chat sync switched on between: the lines get uids, the steps stay. A
/// line pulled into an earlier place moves the steps' lines with it.
#[test]
fn it_goes_on_through_the_conversion_and_a_pull() {
    let mut conn = plain();
    let (a, b) = (note(1), note(2));
    let id = save(&mut conn, None, &[&turn("one", "x")[..], &turn("two", "y")].concat(), &[one(1, &a), one(4, &b)]);
    migrate_chat_sync(&conn).unwrap();
    assert_eq!(again(&conn, id), [one(1, &a), one(4, &b)]);
    // From another device, between the two turns.
    let clock: String = conn.query_row("SELECT hlc FROM chat_lines WHERE chat_id = ? AND seq = 2", [id], |r| r.get(0)).unwrap();
    conn.execute("INSERT INTO chat_lines(chat_id, seq, kind, text, uid, hlc, sent) VALUES (?, 6, 'user', 'from the phone', 'zz', ?, 1)", params![id, format!("{clock}z")]).unwrap();
    assert_eq!(again(&conn, id), [one(1, &a), one(5, &b)]);
    // Pulled while the chat was open: this device's lines are still found.
    let uids: Vec<Option<String>> = load_chat_lines_in(&conn, id).unwrap().into_iter().map(|l| l.0).filter(|u| u.as_deref() != Some("zz")).collect();
    save_step_notes_in(&mut conn, id, &uids, &[one(1, &a), one(4, &b)]).unwrap();
    assert_eq!(again(&conn, id), [one(1, &a), one(5, &b)]);
}
