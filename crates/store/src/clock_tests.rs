use super::*;
use crate::change::Op;
use crate::log::{NoteSync, emit, enable_sync, observe, tick};
use learning_skills_core::Library;

/// The time, for the tests.
const NOW: u64 = 1_750_000_000_000;
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

fn at(ms: u64, device: &str) -> String {
    Hlc { wall_ms: ms, counter: 0, device: device.into() }.to_string()
}

fn wall(h: &str) -> u64 {
    Hlc::parse(h).unwrap().wall_ms
}

fn device(now: u64) -> Connection {
    crate::set_test_clock(Some(now));
    let c = crate::open_in_memory().unwrap();
    enable_sync(&c, Some("lib")).unwrap();
    c
}

fn hlc_of(c: &Connection, id: &str) -> String {
    let (h, p): (String, String) = c.query_row("SELECT hlc, payload FROM pending_changes WHERE change_id = ?", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(Change::from_json(&p).unwrap().hlc, h, "the row and what's sent say the same");
    h
}

#[test]
fn a_clock_is_refused_for_its_form_and_for_being_ahead_never_for_being_old() {
    assert_eq!(hlc::fault(&at(NOW + 10 * MINUTE, "d"), NOW), None);
    assert_eq!(hlc::fault(&at(NOW + 10 * MINUTE + 1, "d"), NOW), Some(hlc::Fault::Ahead));
    assert_eq!(hlc::fault(&at(1, "d"), NOW), None);
    for bad in ["", "soon", "1.0.d", "0001750000000000.000000.", "0001750000000000.1000000.d", "0001750000000000.0000001.d"] {
        assert_eq!(hlc::fault(bad, NOW), Some(hlc::Fault::Bad), "{bad:?}");
    }
    assert_eq!(hlc::fault(&at(u64::MAX, "d"), u64::MAX), None, "no overflow");
}

/// A.1: a clock within the limit is followed, one past it isn't, and one
/// the hub's time explains is (a slow device's edits stay after what it
/// has seen).
#[test]
fn the_clock_follows_another_only_within_ten_minutes_of_the_true_time() {
    let c = device(NOW);
    observe(&c, &at(NOW + 9 * MINUTE, "b")).unwrap();
    assert!(tick(&c).unwrap() > at(NOW + 9 * MINUTE, "b"));
    let c = device(NOW);
    let before = tick(&c).unwrap();
    observe(&c, &at(NOW + HOUR, "b")).unwrap();
    let after = tick(&c).unwrap();
    assert!(before < after && wall(&after) == NOW, "{after}");
    // The hub says this device is an hour slow.
    saw_hub_time(&c, NOW + HOUR, NOW).unwrap();
    observe(&c, &at(NOW + HOUR + 9 * MINUTE, "b")).unwrap();
    assert!(tick(&c).unwrap() > at(NOW + HOUR + 9 * MINUTE, "b"));
    observe(&c, &at(NOW + 2 * HOUR, "b")).unwrap();
    assert!(tick(&c).unwrap() < at(NOW + 2 * HOUR, "b"));
}

/// The hub's time is written once, not at every answer.
#[test]
fn the_same_difference_writes_nothing() {
    let c = device(NOW);
    saw_hub_time(&c, NOW + 5_000, NOW).unwrap();
    let before = c.total_changes();
    saw_hub_time(&c, NOW + 66_000, NOW + 60_000).unwrap();
    assert_eq!(c.total_changes(), before);
    saw_hub_time(&c, u64::MAX, 0).unwrap();
    assert!(!too_far(&c, NOW + HOUR), "a hub's nonsense doesn't overflow");
}

/// Every copy of a waiting change's clock moves together, in order, after
/// every clock kept here within the limit.
#[test]
fn restamping_moves_every_copy_and_keeps_the_order() {
    let c = device(NOW);
    let mut lib = Library::new();
    let (a, b) = (lib.add_for_tests("SYNC TEST a", None), lib.add_for_tests("SYNC TEST b", None));
    crate::set_test_clock(Some(NOW + HOUR));
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    lib.set_title(a, "SYNC TEST a2");
    lib.move_doc(b, Some(a), 0);
    crate::save_changes_in(&c, &mut lib, 2).unwrap();
    let mark = crate::ai_marks::set_ai_level_in(&c, "n", crate::ai_marks::AiLevel::Locked).unwrap();
    // Another device's title, within the limit.
    let seen = at(NOW + 9 * MINUTE, "zzz");
    c.execute("INSERT INTO note_sync(uid, title_hlc) VALUES ('other', ?)", [&seen]).unwrap();
    let before: Vec<Change> = log::pending(&c).unwrap().into_iter().map(|p| p.0).collect();

    crate::set_test_clock(Some(NOW));
    let done = restamp(&c, NOW).unwrap();
    let after: Vec<Change> = log::pending(&c).unwrap().into_iter().map(|p| p.0).collect();
    // All but the lock, whose clock decides nothing: the hub takes it as
    // it is.
    let (after, lock): (Vec<Change>, Vec<Change>) = after.into_iter().partition(|c| !c.op.is_ai_access());
    let before: Vec<Change> = before.into_iter().filter(|c| c.id != mark.id).collect();
    assert_eq!((lock.len(), &lock[0].hlc), (1, &mark.hlc));
    assert_eq!(hlc::fault_of("ai_access", &mark.hlc, NOW), None);
    assert_eq!(done.len(), before.len());
    assert_eq!(after.iter().map(|c| &c.id).collect::<Vec<_>>(), before.iter().map(|c| &c.id).collect::<Vec<_>>(), "their ids");
    assert!(after.windows(2).all(|w| w[0].hlc < w[1].hlc), "their order");
    assert!(after.iter().all(|c| c.hlc > seen && hlc::fault(&c.hlc, NOW).is_none()), "after what was seen, and taken by the hub");
    let of = |kind: &str| after.iter().find(|c| c.op.kind() == kind).unwrap().clone();
    let ns = |uid: &str| NoteSync::load(&c, uid).unwrap().unwrap();
    let (renamed, moved) = (of("renamed"), of("moved"));
    assert_eq!(ns(&renamed.uid).title_hlc, renamed.hlc);
    assert_eq!(ns(&moved.uid).place_hlc, moved.hlc);
    let moves: i64 = c.query_row("SELECT count(*) FROM moves m JOIN pending_changes p ON p.change_id = m.change_id AND p.hlc = m.hlc", [], |r| r.get(0)).unwrap();
    assert_eq!(moves, 3, "two creations and the move");
    let marked: String = c.query_row("SELECT hlc FROM ai_marks", [], |r| r.get(0)).unwrap();
    assert_eq!(marked, hlc_of(&c, &mark.id));
    for h in &after {
        hlc_of(&c, &h.id);
    }
    let after_last = &after.last().unwrap().hlc;
    assert!(tick(&c).unwrap() > *after_last);
    assert!(restamp(&c, NOW).unwrap().is_empty(), "again: nothing");
}

/// Not touched: a change the hub or another device may hold, and one at
/// another device's clock. They wait, with what follows them for the
/// same chat; the rest goes.
#[test]
fn what_another_device_may_hold_keeps_its_clock() {
    let c = device(NOW + HOUR);
    let rename = |uid: &str| emit(&c, Op::NoteRenamed { uid: uid.into(), title: "SYNC TEST".into() }).unwrap();
    let (sent, again, theirs, after, free) = (rename("sent"), rename("again"), rename("theirs"), rename("theirs"), rename("free"));
    c.execute("UPDATE pending_changes SET sent = 1 WHERE change_id = ?", [&sent.id]).unwrap();
    c.execute("INSERT INTO restated VALUES (?)", [&again.id]).unwrap();
    let far = at(NOW + 2 * HOUR, "phone");
    c.execute("UPDATE pending_changes SET hlc = ?1, payload = replace(payload, hlc, ?1) WHERE change_id = ?2", [&far, &theirs.id]).unwrap();

    crate::set_test_clock(Some(NOW));
    let done = restamp(&c, NOW).unwrap();
    assert_eq!(done, HashSet::from([after.id.clone(), free.id]));
    assert_eq!((hlc_of(&c, &sent.id), hlc_of(&c, &again.id), hlc_of(&c, &theirs.id)), (sent.hlc, again.hlc, far));
    let (aside, waiting) = set_aside(&c, NOW).unwrap();
    assert_eq!((aside, waiting), (HashSet::from([again.id, theirs.id, after.id]), 2));
}

fn with_chats(now: u64) -> Connection {
    let c = device(now);
    crate::chat::chat_schema(&c).unwrap();
    crate::chat::migrate_chat_sync(&c).unwrap();
    c
}

fn said(text: &str) -> crate::chat::ChatLine {
    crate::chat::ChatLine { kind: "user".into(), text: text.into() }
}

/// A chat with lines from a clock that ran ahead (this device's own, or
/// another's it doesn't follow): what's written after them stays after
/// them, and outside a cut made then.
#[test]
fn a_new_line_goes_after_lines_from_a_clock_that_ran_ahead() {
    let mut c = with_chats(NOW + HOUR);
    let mut lines = vec![said("one"), said("two")];
    let id = crate::chat::save_chat_in(&mut c, None, "SYNC TEST", &lines, 1).unwrap();
    crate::chat::cut_chats_in(&c).unwrap();
    // Another device's, further ahead.
    c.execute("INSERT INTO chat_lines(chat_id, seq, kind, text, uid, hlc, sent) VALUES (?, 2, 'user', 'three', 'l3', ?, 1)", params![id, at(NOW + 2 * HOUR, "zzz")]).unwrap();
    lines.push(said("three"));

    crate::set_test_clock(Some(NOW));
    restamp(&c, NOW).unwrap();
    lines.push(said("four"));
    crate::chat::save_chat_in(&mut c, Some(id), "SYNC TEST", &lines, 2).unwrap();
    lines.push(said("five"));
    crate::chat::save_chat_in(&mut c, Some(id), "SYNC TEST", &lines, 2).unwrap();
    let now: Vec<String> = crate::chat::load_chat_lines_in(&c, id).unwrap().into_iter().map(|l| l.1.text).collect();
    assert_eq!(now, ["one", "two", "three", "four", "five"]);
    assert_eq!(crate::chat::chat_cut_in(&c, id), 2, "only what was cut");
    assert!(wall(&tick(&c).unwrap()) < NOW + MINUTE, "this device's own clock is right");
}

/// Deleted Notes: a delete made after the clock was put back is listed,
/// and one emptied before stays hidden.
#[test]
fn a_delete_after_the_clock_was_put_back_is_listed() {
    let c = device(NOW + HOUR);
    let mut lib = Library::new();
    let (a, b) = (lib.add_for_tests("SYNC TEST a", None), lib.add_for_tests("SYNC TEST b", None));
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    lib.remove(a);
    crate::save_changes_in(&c, &mut lib, 2).unwrap();
    // As an older build's "Empty" kept it.
    let all = |c: &Connection| crate::trash::trashed(c, crate::now_ms()).unwrap();
    write_meta_in(&c, crate::trash::META_EMPTIED_BEFORE, &all(&c)[0].deleted_hlc).unwrap();
    assert!(all(&c).is_empty());

    crate::set_test_clock(Some(NOW));
    restamp(&c, NOW).unwrap();
    assert!(all(&c).is_empty(), "still hidden");
    lib.remove(b);
    crate::save_changes_in(&c, &mut lib, 3).unwrap();
    assert_eq!(all(&c).iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["SYNC TEST b"]);
}

/// After a start over: what was made for it, with a new id at this
/// device's clock then, is given a new time too. A title sent again at
/// its first time isn't.
#[test]
fn a_body_made_for_a_start_over_is_put_back_too() {
    let c = device(NOW + HOUR);
    let body = emit(&c, Op::NoteBodySet { uid: "a".into(), base_rev: 0, body: "[]".into() }).unwrap();
    let title = emit(&c, Op::NoteRenamed { uid: "b".into(), title: "SYNC TEST".into() }).unwrap();
    c.execute("INSERT INTO restated SELECT change_id FROM pending_changes", []).unwrap();
    crate::set_test_clock(Some(NOW));
    assert_eq!(restamp(&c, NOW).unwrap(), HashSet::from([body.id]));
    assert_eq!(hlc_of(&c, &title.id), title.hlc);
}

fn made(c: &Connection, lib: &mut Library, id: learning_skills_core::DocId, title: &str) {
    lib.set_automatic_title(id, title);
    lib.set_title(id, title);
    crate::save_changes_in(c, lib, 1).unwrap();
}

/// A title made from a note's words goes just after the one it replaces,
/// however late it's typed; one for each key is one change while it
/// waits; and this device's own next changes are later than all of it.
#[test]
fn a_made_title_is_stamped_after_the_title_it_replaces() {
    let c = device(NOW);
    let mut lib = Library::new();
    let a = lib.add_for_tests("", None);
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    let uid = NoteSync::all(&c).unwrap()[0].uid.clone();
    let ns = || NoteSync::load(&c, &uid).unwrap().unwrap();
    let first = ns().title_hlc;
    let renames = || log::pending(&c).unwrap().into_iter().map(|p| p.0).filter(|c| c.op.kind() == "renamed").collect::<Vec<_>>();

    for (later, title) in [(0, "W"), (HOUR, "Wo"), (2 * HOUR, "Words")] {
        crate::set_test_clock(Some(NOW + later));
        made(&c, &mut lib, a, title);
        let [r] = &renames()[..] else { panic!("one change") };
        assert_eq!((r.hlc.clone(), ns().title.as_str()), (ns().title_hlc, title));
        assert!(matches!(&r.op, Op::NoteRenamed { title: t, .. } if t == title));
        assert!(r.hlc > first && wall(&r.hlc) == NOW && hlc::is_fixed(&r.hlc), "{}", r.hlc);
        hlc_of(&c, &r.id);
        assert!(tick(&c).unwrap() > r.hlc);
    }
    // On its way: it isn't changed any more; the next is a change after it.
    let sent = renames()[0].clone();
    c.execute("UPDATE pending_changes SET sent = 1 WHERE change_id = ?", [&sent.id]).unwrap();
    made(&c, &mut lib, a, "Words more");
    let after = renames();
    assert_eq!((after.len(), &after[0]), (2, &sent));
    assert!(after[1].hlc > sent.hlc && wall(&after[1].hlc) == NOW);
    // A person's, and one made after that person's was deleted.
    lib.set_title(a, "Mine");
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    assert_eq!(wall(&ns().title_hlc), NOW + 2 * HOUR);
    assert_eq!(lib.automatic_title(a), None, "the same words again would be theirs");
    lib.set_title(a, "");
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    let emptied = ns().title_hlc;
    crate::set_test_clock(Some(NOW + 3 * HOUR));
    made(&c, &mut lib, a, "Again");
    assert!(ns().title_hlc >= emptied && wall(&ns().title_hlc) == NOW + 2 * HOUR);
    crate::set_test_clock(None);
}

/// A person who clears a made title, or types the same words, gives a
/// title: at the time they do it.
#[test]
fn a_made_title_cleared_or_typed_by_hand_is_given() {
    for typed in ["", "Words"] {
        let c = device(NOW);
        let mut lib = Library::new();
        let a = lib.add_for_tests("", None);
        crate::save_changes_in(&c, &mut lib, 1).unwrap();
        made(&c, &mut lib, a, "Words");
        crate::set_test_clock(Some(NOW + HOUR));
        lib.title_given(a);
        lib.set_title(a, "");
        crate::save_changes_in(&c, &mut lib, 1).unwrap();
        if !typed.is_empty() {
            crate::set_test_clock(Some(NOW + 2 * HOUR));
            lib.set_title(a, typed);
            crate::save_changes_in(&c, &mut lib, 1).unwrap();
        }
        let want = if typed.is_empty() { NOW + HOUR } else { NOW + 2 * HOUR };
        assert_eq!(wall(&NoteSync::all(&c).unwrap()[0].title_hlc), want, "{typed:?}");
    }
    crate::set_test_clock(None);
}

/// Over a title this device set while its clock ran ahead, that went
/// before the clock was put right: at a time the hub takes, and the later
/// one is kept for when ours has gone. The same when it's the first change
/// since, before the hub refused any; and for a person's title.
#[test]
fn a_title_over_one_from_a_clock_that_ran_ahead() {
    for (first, by_hand) in [(false, false), (true, false), (true, true)] {
        let c = device(NOW + HOUR);
        let mut lib = Library::new();
        let a = lib.add_for_tests("", None);
        crate::save_changes_in(&c, &mut lib, 1).unwrap();
        c.execute("DELETE FROM pending_changes", []).unwrap();
        crate::set_test_clock(Some(NOW));
        if !first {
            restamp(&c, NOW).unwrap();
        }
        if by_hand {
            lib.set_title(a, "Words");
            crate::save_changes_in(&c, &mut lib, 1).unwrap();
        } else {
            made(&c, &mut lib, a, "Words");
        }
        restamp(&c, NOW).unwrap();
        let ns = NoteSync::all(&c).unwrap().remove(0);
        assert_eq!((ns.title.as_str(), hlc::fault(&ns.title_hlc, NOW)), ("Words", None), "{}", ns.title_hlc);
        assert_eq!(later(&c).titles.get(&ns.uid).map(|t| t.0.as_str()), Some(""), "settled once ours has gone");
        assert_eq!(hlc::fault(&tick(&c).unwrap(), NOW), None, "nor does it take the clock along");
    }
    // One that never went is put back itself: nothing to keep.
    let c = device(NOW + HOUR);
    let mut lib = Library::new();
    let a = lib.add_for_tests("", None);
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    crate::set_test_clock(Some(NOW));
    made(&c, &mut lib, a, "Words");
    assert_eq!(later(&c), Later::default());
    // One whose push never got there (marked sent, then refused with the
    // next): put back too, it stays the earlier of the two.
    let c = device(NOW + HOUR);
    let mut lib = Library::new();
    let a = lib.add_for_tests("First", None);
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    c.execute("UPDATE pending_changes SET sent = 1", []).unwrap();
    crate::set_test_clock(Some(NOW));
    lib.set_title(a, "Second");
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    c.execute("UPDATE pending_changes SET sent = 0", []).unwrap();
    restamp(&c, NOW).unwrap();
    let ns = NoteSync::all(&c).unwrap().remove(0);
    assert!(later(&c).titles[&ns.uid].1 < ns.title_hlc, "it doesn't come back");
    crate::set_test_clock(None);
}

/// The single-note save says it too, and a clock that can't be read
/// counts as the oldest.
#[test]
fn a_made_title_by_the_notes_own_save_and_over_an_unreadable_clock() {
    let c = device(NOW);
    let mut lib = Library::new();
    let a = lib.add_for_tests("", None);
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    c.execute("UPDATE note_sync SET title_hlc = 'soon'", []).unwrap();
    crate::set_test_clock(Some(NOW + HOUR));
    lib.set_automatic_title(a, "Words");
    lib.set_title(a, "Words");
    crate::library_io::save_note_in(&c, &mut lib, a, 1).unwrap();
    let ns = NoteSync::all(&c).unwrap().remove(0);
    assert_eq!(ns.title, "Words");
    assert!(hlc::is_fixed(&ns.title_hlc) && wall(&ns.title_hlc) == 0, "{}", ns.title_hlc);
    assert_eq!(hlc::fault(&ns.title_hlc, NOW), None, "the hub takes it");
    crate::set_test_clock(None);
}

/// This device's clock ran ahead: the repair gives the note's creation and
/// its made title new times in their order, in every place they're kept.
#[test]
fn a_made_title_goes_through_the_clock_repair() {
    let c = device(NOW + HOUR);
    let mut lib = Library::new();
    let a = lib.add_for_tests("", None);
    crate::save_changes_in(&c, &mut lib, 1).unwrap();
    made(&c, &mut lib, a, "Words");
    crate::set_test_clock(Some(NOW));
    assert_eq!(restamp(&c, NOW).unwrap().len(), 2);
    let after: Vec<Change> = log::pending(&c).unwrap().into_iter().map(|p| p.0).collect();
    assert_eq!(after.iter().map(|c| c.op.kind()).collect::<Vec<_>>(), ["created", "renamed"]);
    assert!(after[0].hlc < after[1].hlc && after.iter().all(|c| hlc::fault(&c.hlc, NOW).is_none()));
    let ns = NoteSync::all(&c).unwrap().remove(0);
    assert_eq!((ns.title_hlc, ns.place_hlc), (after[1].hlc.clone(), after[0].hlc.clone()));
    assert_eq!(set_aside(&c, NOW).unwrap().1, 0, "nothing stays behind");
    crate::set_test_clock(None);
}
