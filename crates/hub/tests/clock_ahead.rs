//! The hub refuses a change stamped more than ten minutes ahead of its
//! own time, and the device that sent it puts itself right
//! (docs/parked/design/hub-clock-check.md).

mod common;

use common::*;
use learning_skills_hub::testing::fake_hub;
use learning_skills_hub::{Hub, PushError, SharedHub, SqliteStorage};
use learning_skills_store::change::{Change, Op};
use learning_skills_store::hlc::Hlc;
use learning_skills_store::{log, set_test_clock, write_meta_in};
use learning_skills_sync::{Event, SyncReport, sync_once};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const NOW: u64 = 1_750_000_000_000;
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

fn at(ms: u64, device: &str) -> String {
    Hlc { wall_ms: ms, counter: 0, device: device.into() }.to_string()
}

fn change(id: &str, hlc: &str) -> Change {
    Change::new(id.into(), "d".into(), "D".into(), hlc.into(), LIBRARY.into(), Op::NoteRenamed { uid: "u".into(), title: "SYNC TEST".into() })
}

/// A hub with a time of its own.
fn hub() -> (SharedHub, Arc<AtomicU64>) {
    let (hub, time) = (fake_hub(LIBRARY), Arc::new(AtomicU64::new(NOW)));
    let t = time.clone();
    hub.lock().unwrap().set_clock(move || t.load(Ordering::Relaxed));
    set_test_clock(Some(NOW));
    (hub, time)
}

fn stored(h: &Hub) -> Vec<String> {
    h.pull(None, 1000).unwrap().changes.into_iter().map(|p| p.change.id).collect()
}

fn waiting(d: &Device) -> usize {
    log::pending(&d.conn).unwrap().iter().filter(|p| !p.2).count()
}

fn sync(d: &Device) -> SyncReport {
    sync_once(&d.conn, &d.t).unwrap()
}

/// Everyone syncs until nothing is left, on the right time.
fn agree(devices: &[&Device]) {
    set_test_clock(Some(NOW + MINUTE));
    settle(devices);
    assert_same(devices);
    let clocks = |d: &Device| -> Vec<(String, String, String)> {
        d.conn.prepare("SELECT uid, title_hlc, place_hlc FROM note_sync ORDER BY uid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<Result<_, _>>().unwrap()
    };
    for d in &devices[1..] {
        assert_eq!(clocks(d), clocks(devices[0]), "{}'s title and place clocks", d.name);
    }
}

#[test]
fn a_push_with_one_change_too_far_ahead_is_refused_whole() {
    for storage in ["memory", "sqlite"] {
        let mut h = if storage == "memory" { Hub::in_memory(LIBRARY) } else { Hub::new(Box::new(SqliteStorage::in_memory().unwrap()), "local", LIBRARY) };
        h.set_clock(|| NOW);
        h.push(&[change("old", &at(1, "d")), change("nine", &at(NOW + 9 * MINUTE, "d"))]).unwrap();
        let far = change("eleven", &at(NOW + 11 * MINUTE, "d"));
        let Err(PushError::Clock(r)) = h.push(&[change("nine", &at(NOW, "d")), change("fine", &at(NOW, "d")), far]) else { panic!("{storage}: taken") };
        assert_eq!((r.bad, r.hub_ms, r.change.as_str()), (false, NOW, "eleven"));
        assert_eq!(r.new, ["fine", "eleven"], "not the one it has");
        assert_eq!(stored(&h), ["old", "nine"], "{storage}: nothing of it stored");
        // One it has already is taken again, whatever its clock says now.
        let again = h.push(&[change("nine", &at(NOW + HOUR, "d"))]).unwrap();
        assert_eq!(again.acked, Some((2, "nine".into())));
        // Another device's clock is fine (a chat line sent again); one
        // that isn't a clock isn't.
        h.push(&[change("theirs", &at(NOW, "someone-else"))]).unwrap();
        for bad in ["soon", "1.0.d", "0001750000000000.1000000.d"] {
            assert!(matches!(h.push(&[change("bad", bad)]), Err(PushError::Clock(r)) if r.bad), "{storage}: {bad}");
        }
    }
}

/// The phone's own clock is wrong: its changes wait, it still gets the
/// Mac's, and it says by how much. Put right, they go, in order, once.
#[test]
fn a_phone_an_hour_ahead_waits_and_goes_once_its_clock_is_right() {
    let (hub, _) = hub();
    let (mut mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"));
    let folder = mac.create("SYNC TEST folder", None, "one");
    sync(&mac);
    set_test_clock(Some(NOW + HOUR));
    let note = phone.create("SYNC TEST made", None, "words");
    let r = sync(&phone);
    assert_eq!((r.pushed, r.clock.refused, r.clock.apart_min), (0, true, Some(60)));
    assert!(r.clock.message("the Mac").unwrap().contains("60 minutes"));
    assert_eq!(phone.title(&folder).as_deref(), Some("SYNC TEST folder"), "it still pulls");
    assert!(phone.move_to(&note, Some(&folder), 0));
    phone.rename(&note, "SYNC TEST renamed");
    phone.set_text(&note, "words, more");
    let n = waiting(&phone);
    sync(&phone);
    assert_eq!(waiting(&phone), n, "nothing marked pushed");
    assert_eq!(stored(&hub.lock().unwrap()).len(), 1);

    set_test_clock(Some(NOW + MINUTE));
    let r = sync(&phone);
    assert!(!r.clock.refused && r.clock.restamped >= n && r.clock.message("the Mac").is_none(), "{:?}", r.clock);
    assert_eq!(waiting(&phone), 0, "in one round");
    agree(&[&mac, &phone]);
    assert_eq!((mac.title(&note).as_deref(), mac.parent(&note)), (Some("SYNC TEST renamed"), Some(folder)));
    assert_eq!(mac.texts(&note), ["words, more"]);
    let on_hub = stored(&hub.lock().unwrap());
    // Read again from the start: nothing more.
    let before = (mac.snapshot(), phone.snapshot());
    for d in [&mac, &phone] {
        d.conn.execute("DELETE FROM meta WHERE key IN (?, ?)", [log::META_CURSOR, log::META_CURSOR_ID]).unwrap();
        sync(d);
    }
    assert_eq!((mac.snapshot(), phone.snapshot()), before);
    assert_eq!(stored(&hub.lock().unwrap()), on_hub);
}

/// A chat line's and an AI lock's clock decide nothing: far ahead, they
/// are taken as they are, and only a clock that isn't one is refused.
#[test]
fn chat_lines_and_locks_are_taken_whatever_their_time() {
    let (hub, _) = hub();
    let line = |id: &str, hlc: &str| Change::new(id.into(), "d".into(), "D".into(), hlc.into(), LIBRARY.into(), Op::ChatLineAdded { uid: format!("l-{id}"), chat_uid: "c".into(), kind: "user".into(), text: "SYNC TEST".into(), ts: 1, provider: "claude".into(), part: 1, parts: 1 });
    let lock = Change::new("lock".into(), "d".into(), "D".into(), at(NOW + HOUR, "d"), LIBRARY.into(), Op::NoteAiAccessSet { uid: "u".into(), mark: "m".into(), level: "locked".into(), covers: vec![] });
    let mut h = hub.lock().unwrap();
    h.push(&[line("a", &at(NOW + HOUR, "d")), lock]).unwrap();
    assert_eq!(stored(&h), ["a", "lock"]);
    assert!(matches!(h.push(&[line("b", "soon")]), Err(PushError::Clock(r)) if r.bad));
    // Its lines are counted once more after one is added in the same push.
    let delete = |id: &str| Change::new(id.into(), "d".into(), "D".into(), at(NOW, "d"), LIBRARY.into(), Op::ChatDeleted { uid: "c".into(), lines: 1 });
    let r = h.push(&[delete("d1"), line("c", &at(NOW, "d")), delete("d2")]).unwrap();
    assert_eq!(r.stale, ["d2"], "it missed the line before it");
}

/// A lock and a chat line from a clock a day ahead win nothing: a later
/// change of that lock counts on every device, the same line sent again
/// with other words changes nothing, a new line goes after it, and
/// neither the hub's time nor another device's clock moves.
#[test]
fn a_far_ahead_lock_or_line_wins_nothing_and_moves_no_clock() {
    use learning_skills_store::ai_marks::{AiLevel, ai_level_in, set_ai_level_in};
    use learning_skills_store::chat;
    const DAY: u64 = 24 * HOUR;
    let (hub, time) = hub();
    let (a, b) = (Device::new(&hub, "A"), Device::new(&hub, "B"));
    for d in [&a, &b] {
        chat::migrate_chat_sync(&d.conn).unwrap();
    }
    let round = |d: &Device| sync_once(&d.conn, &learning_skills_hub::LocalTransport { hub: d.t.hub.clone() }).unwrap();
    // A locks a note with its clock a day ahead.
    set_test_clock(Some(NOW + DAY));
    let lock = set_ai_level_in(&a.conn, "note", AiLevel::Locked).unwrap();
    assert!(lock.hlc > at(NOW + 23 * HOUR, ""));
    set_test_clock(Some(NOW));
    let r = round(&a);
    assert_eq!((r.clock.refused, r.clock.kept_back, waiting(&a)), (false, 0, 0), "the lock goes at once");
    // A chat with a line as far ahead, from an app that sent it so.
    let op = |id: &str, hlc: String, op: Op| Change::new(id.into(), "c".into(), "C".into(), hlc, LIBRARY.into(), op);
    let line = |id: &str, text: &str, ms: u64| op(id, at(ms, "c"), Op::ChatLineAdded { uid: "line".into(), chat_uid: "chat".into(), kind: "user".into(), text: text.into(), ts: 1, provider: "claude".into(), part: 1, parts: 1 });
    hub.lock().unwrap().push(&[op("chat", at(NOW, "c"), Op::ChatCreated { uid: "chat".into(), created: NOW as i64 }), line("first", "SYNC TEST first", NOW + DAY), line("again", "SYNC TEST again", NOW + 2 * DAY)]).unwrap();
    round(&b);
    assert_eq!(ai_level_in(&b.conn, "note").unwrap(), AiLevel::Locked);

    // B, on the right time, changes the lock: it counts on both.
    let open = set_ai_level_in(&b.conn, "note", AiLevel::None).unwrap();
    assert!(open.hlc < at(NOW + MINUTE, ""), "B's clock didn't follow: {}", open.hlc);
    round(&b);
    round(&a);
    for d in [&a, &b] {
        assert_eq!(ai_level_in(&d.conn, "note").unwrap(), AiLevel::None, "{}", d.name);
        let chat = chat::list_chats_in(&d.conn).unwrap().remove(0);
        assert!(chat.updated <= (NOW / 1000) as i64, "{}: a line from tomorrow doesn't keep it on top", d.name);
        let id = chat.id;
        let lines: Vec<String> = chat::load_chat_lines_in(&d.conn, id).unwrap().into_iter().map(|l| l.1.text).collect();
        assert_eq!(lines, ["SYNC TEST first"], "{}: once, as it came first", d.name);
        let clock = learning_skills_store::read_meta_in(&d.conn, log::META_HLC).unwrap();
        assert!(d.name == "A" || clock < at(NOW + MINUTE, ""), "{}: {clock}", d.name);
    }
    assert_eq!((hub.lock().unwrap().now_ms(), time.load(Ordering::Relaxed)), (NOW, NOW));
    // And a title that far ahead is still refused.
    assert!(matches!(hub.lock().unwrap().push(&[change("title", &at(NOW + DAY, "c"))]), Err(PushError::Clock(_))));
}

/// Only the stamps ran ahead (a clock followed by an older build): put
/// right in the same round, nobody told, however many pushes it takes.
#[test]
fn stamps_that_ran_ahead_are_put_right_in_the_same_round() {
    let (hub, _) = hub();
    let (mut mac, phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"));
    write_meta_in(&mac.conn, log::META_HLC, &at(NOW + HOUR, "x")).unwrap();
    for i in 0..130 {
        mac.create(&format!("SYNC TEST {i}"), None, "");
    }
    let r = sync(&mac);
    assert_eq!((r.clock.restamped, waiting(&mac)), (130, 0));
    assert!(r.clock.message("the Mac").is_none());
    let last = learning_skills_store::read_meta_in(&mac.conn, log::META_HLC).unwrap();
    assert!(last < at(NOW + MINUTE, ""), "{last}");
    agree(&[&mac, &phone]);
}

/// The answer to a push was lost, and the same change goes again beside
/// a new one that's refused: what the hub took keeps its clock,
/// everywhere, and only the new one gets another.
#[test]
fn a_change_the_hub_took_keeps_its_clock_when_a_later_push_is_refused() {
    let (hub, time) = hub();
    let (mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"));
    let (a, b) = (phone.create("SYNC TEST a", None, ""), phone.create("SYNC TEST b", None, ""));
    settle(&[&mac, &phone]);
    // The hub was an hour ahead too, so it took the first rename.
    time.store(NOW + HOUR, Ordering::Relaxed);
    set_test_clock(Some(NOW + HOUR));
    phone.rename(&a, "SYNC TEST a, taken");
    phone.t.faults.borrow_mut().drop_push_answer = true;
    assert!(sync_once(&phone.conn, &phone.t).is_err());
    phone.t.faults.borrow_mut().drop_push_answer = false;
    phone.rename(&b, "SYNC TEST b, refused");
    // Both put right.
    time.store(NOW, Ordering::Relaxed);
    set_test_clock(Some(NOW));
    let r = sync(&phone);
    assert_eq!((r.clock.restamped, waiting(&phone)), (1, 0), "{:?}", r.clock);
    let renames: Vec<Change> = hub.lock().unwrap().pull(None, 100).unwrap().changes.into_iter().map(|p| p.change).filter(|c| c.op.kind() == "renamed").collect();
    assert_eq!(renames.len(), 2);
    assert!(renames[0].hlc > at(NOW + 59 * MINUTE, "") && renames[1].hlc < at(NOW + MINUTE, ""), "{renames:?}");
    agree(&[&mac, &phone]);
    assert_eq!(mac.title(&a).as_deref(), Some("SYNC TEST a, taken"));
}

/// The Mac's clock was wrong when it renamed and moved a note, and its
/// hub's with it. The phone doesn't follow that clock, so it isn't locked
/// out; what it sets over it loses on every device, itself included, and
/// it says so.
#[test]
fn a_title_and_place_set_over_a_later_clock_end_the_same_on_every_device() {
    let (hub, time) = hub();
    let (mut mac, mut phone, pad) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"), Device::new(&hub, "iPad"));
    let (a, b, n) = (mac.create("SYNC TEST a", None, ""), mac.create("SYNC TEST b", None, ""), mac.create("SYNC TEST n", None, ""));
    settle(&[&mac, &phone, &pad]);
    time.store(NOW + HOUR, Ordering::Relaxed);
    set_test_clock(Some(NOW + HOUR));
    mac.rename(&n, "SYNC TEST from the Mac");
    assert!(mac.move_to(&n, Some(&a), 0));
    mac.sync();
    time.store(NOW + MINUTE, Ordering::Relaxed);
    set_test_clock(Some(NOW + MINUTE));
    phone.sync();
    phone.rename(&n, "SYNC TEST from the phone");
    assert!(phone.move_to(&n, Some(&b), 0));
    let r = sync(&phone);
    assert!(!r.clock.refused && waiting(&phone) == 0, "not locked out");
    assert!(r.events.iter().any(|e| matches!(e, Event::TitleDropped { kept, dropped, .. } if kept.ends_with("the Mac") && dropped.ends_with("the phone"))), "{:?}", r.events);
    assert!(r.events.iter().any(|e| matches!(e, Event::PlaceDropped { kept_parent, ours_lost: true, .. } if kept_parent.as_deref() == Some(&a))), "{:?}", r.events);
    agree(&[&mac, &phone, &pad]);
    assert_eq!((phone.title(&n).as_deref(), phone.parent(&n)), (Some("SYNC TEST from the Mac"), Some(a)));
}

/// A slow phone: by the hub's time it still follows the Mac's clock, so
/// its rename, made after seeing the Mac's, wins.
#[test]
fn a_slow_phone_s_rename_after_the_mac_s_wins() {
    let (hub, _) = hub();
    let (mut mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"));
    phone.t.tells_time.set(true);
    let n = mac.create("SYNC TEST n", None, "");
    mac.sync();
    set_test_clock(Some(NOW - HOUR));
    let r = sync(&phone);
    assert_eq!((r.clock.apart_min, r.clock.refused), (Some(60), false));
    phone.rename(&n, "SYNC TEST after");
    sync(&phone);
    agree(&[&mac, &phone]);
    assert_eq!(mac.title(&n).as_deref(), Some("SYNC TEST after"));
}

/// One change at another device's clock, too far ahead (sent again for a
/// hub that lost it): it waits, with what follows it for the same note,
/// and everything else goes. It goes when its time comes.
#[test]
fn a_change_at_another_device_s_clock_waits_and_holds_only_its_own_note() {
    let (hub, time) = hub();
    let mut mac = Device::new(&hub, "Mac");
    let (n, other) = (mac.create("SYNC TEST n", None, ""), mac.create("SYNC TEST other", None, ""));
    sync(&mac);
    mac.rename(&n, "SYNC TEST theirs");
    let far = at(NOW + HOUR, "phone");
    mac.conn.execute("UPDATE pending_changes SET payload = replace(payload, hlc, ?1), hlc = ?1 WHERE pushed = 0", [&far]).unwrap();
    mac.conn.execute("UPDATE note_sync SET title_hlc = ? WHERE uid = ?", [&far, &n]).unwrap();
    mac.delete(&n);
    mac.rename(&other, "SYNC TEST goes");
    for _ in 0..2 {
        let r = sync(&mac);
        assert_eq!((r.clock.kept_back, r.clock.refused, waiting(&mac)), (1, false, 2), "kept, not sent, not dropped");
        assert!(r.clock.message("the Mac").unwrap().starts_with("1 change carries"));
    }
    let kinds: Vec<&str> = hub.lock().unwrap().pull(None, 100).unwrap().changes.iter().map(|p| p.change.op.kind()).collect();
    assert_eq!(kinds, ["created", "created", "renamed"]);
    time.store(NOW + HOUR, Ordering::Relaxed);
    set_test_clock(Some(NOW + HOUR));
    let r = sync(&mac);
    assert_eq!((r.clock.kept_back, waiting(&mac)), (0, 0));
}

/// Another device's title, passed over for one here whose clock ran
/// ahead: ours, given a new time, is still the later one, as the notice
/// said. Every device ends with it.
#[test]
fn a_title_passed_over_for_one_put_back_still_loses_everywhere() {
    let (hub, _) = hub();
    let (mut mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"));
    let n = mac.create("SYNC TEST n", None, "");
    settle(&[&mac, &phone]);
    // The Mac is five minutes fast: within the limit.
    set_test_clock(Some(NOW + 5 * MINUTE));
    mac.rename(&n, "SYNC TEST from the Mac");
    mac.sync();
    set_test_clock(Some(NOW + 24 * HOUR));
    phone.rename(&n, "SYNC TEST from the phone");
    assert!(sync(&phone).clock.refused);
    set_test_clock(Some(NOW + MINUTE));
    sync(&phone);
    agree(&[&mac, &phone]);
    assert_eq!(mac.title(&n).as_deref(), Some("SYNC TEST from the phone"));
}

/// The same with the Mac's title applied first, and with one past the
/// limit when it came and within it when the phone renamed over it.
#[test]
fn a_title_renamed_over_ends_the_same_whatever_its_clock() {
    for (mac_at, phone_at) in [(5 * MINUTE, 24 * HOUR), (HOUR, 52 * MINUTE)] {
        let (hub, time) = hub();
        let (mut mac, mut phone, pad) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"), Device::new(&hub, "iPad"));
        let n = mac.create("SYNC TEST n", None, "");
        time.store(NOW + mac_at, Ordering::Relaxed);
        set_test_clock(Some(NOW + mac_at));
        mac.rename(&n, "SYNC TEST from the Mac");
        mac.sync();
        time.store(NOW, Ordering::Relaxed);
        set_test_clock(Some(NOW));
        sync(&phone);
        assert_eq!(phone.title(&n).as_deref(), Some("SYNC TEST from the Mac"));
        set_test_clock(Some(NOW + phone_at));
        phone.rename(&n, "SYNC TEST from the phone");
        if phone_at < mac_at {
            time.store(NOW + phone_at, Ordering::Relaxed);
        } else {
            set_test_clock(Some(NOW));
        }
        settle(&[&phone, &mac, &pad]);
        assert_same(&[&phone, &mac, &pad]);
    }
}

/// The hub took a body and lost it in a restore; the push after it is
/// refused for another change's clock. The body goes as it was first
/// sent, and words typed since go as a change of their own, so a device
/// that had it already gets them.
#[test]
fn a_change_with_a_good_clock_isnt_reopened_by_a_refusal() {
    let (hub, _) = hub();
    let (mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "iPhone"));
    let note = phone.create("SYNC TEST n", None, "one");
    phone.t.faults.borrow_mut().drop_push_answer = true;
    assert!(sync_once(&phone.conn, &phone.t).is_err());
    phone.t.faults.borrow_mut().drop_push_answer = false;
    let id = stored(&hub.lock().unwrap())[0].clone();
    mac.sync();
    // Restored to before it.
    *hub.lock().unwrap() = Hub::in_memory(LIBRARY);
    hub.lock().unwrap().set_clock(|| NOW);
    set_test_clock(Some(NOW + HOUR));
    phone.create("SYNC TEST ahead", None, "");
    assert!(sync(&phone).clock.refused);
    let sent: i64 = phone.conn.query_row("SELECT sent FROM pending_changes WHERE change_id = ?", [&id], |r| r.get(0)).unwrap();
    assert_eq!(sent, 1, "still the change the Mac may have");
    phone.set_text(&note, "one\n\ntwo");
    set_test_clock(Some(NOW));
    settle(&[&phone, &mac]);
    assert_same(&[&phone, &mac]);
    assert_eq!(mac.texts(&note), ["one", "two"]);
}
