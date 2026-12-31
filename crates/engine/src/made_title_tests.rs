//! A title made from a note's words (the Mac's `auto_title`) goes out at a
//! clock just after the title it replaces, so one a person gives anywhere
//! since wins on every device, whenever the words were typed.

use super::blocks_tests::{Mac, engine, pair};
use super::*;
use learning_skills_core::DocId;
use learning_skills_hub::testing::FakeTransport;
use learning_skills_store::{log, read_library, save_changes_in};

fn later() {
    std::thread::sleep(std::time::Duration::from_millis(5));
}

impl Mac {
    /// `title` made from note `uid`'s words, saved. The library is read
    /// again for each, so nothing is remembered in between, as after a
    /// quit.
    fn made(&self, uid: &str, title: &str) {
        let id: i64 = self.conn.query_row("SELECT id FROM cards WHERE uid = ?", [uid], |r| r.get(0)).unwrap();
        let mut lib = read_library(&self.conn).unwrap();
        lib.set_automatic_title(DocId(id as u64), title);
        lib.set_title(DocId(id as u64), title);
        save_changes_in(&self.conn, &mut lib, learning_skills_store::now()).unwrap();
    }

    fn title(&self, uid: &str) -> String {
        self.conn.query_row("SELECT title FROM cards WHERE uid = ?", [uid], |r| r.get(0)).unwrap()
    }

    fn waiting(&self) -> i64 {
        self.conn.query_row("SELECT count(*) FROM pending_changes", [], |r| r.get(0)).unwrap()
    }
}

fn title(e: &Engine, uid: &str) -> String {
    // The phone's list says "Untitled" for a note without one.
    let shown = e.tree().unwrap().into_iter().find(|n| n.uid == uid).unwrap().title;
    if shown == learning_skills_core::links::shown_title("") { String::new() } else { shown }
}

/// An untitled note both devices have.
fn untitled() -> (Engine, Mac, FakeTransport, String) {
    let (phone, mac, pt, _) = pair();
    let uid = phone.create_note(None, String::new()).unwrap();
    phone.set_markdown(uid.clone(), "words".into()).unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    assert_eq!(mac.title(&uid), "");
    later();
    (phone, mac, pt, uid)
}

/// Given on the phone before the Mac's words were typed, or after; the
/// phone's round first, or the Mac's.
#[test]
fn a_given_title_wins_over_one_made_whenever_that_was() {
    for given_first in [true, false] {
        for phone_first in [true, false] {
            let what = format!("given first: {given_first}, the phone's round first: {phone_first}");
            let (phone, mac, pt, uid) = untitled();
            let give = || phone.rename(uid.clone(), "Given".into()).unwrap();
            if given_first {
                give();
                later();
            }
            for t in ["W", "Wo", "Words"] {
                mac.made(&uid, t);
            }
            later();
            if !given_first {
                give();
            }
            let mut said = vec![];
            let mut round = || said.extend(phone.sync_via(&pt, true, 800).unwrap().titles_dropped);
            if phone_first {
                round();
            }
            for _ in 0..3 {
                mac.sync();
                round();
            }
            assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), ("Given", "Given"), "{what}");
            assert_eq!(mac.waiting(), 0, "{what}: nothing is left behind");
            // The phone hears of the made one once at most, not for each key.
            assert!(said.len() <= 1, "{what}: {said:?}");
            assert!(said.iter().all(|d| (d.kept.as_str(), d.dropped.as_str()) == ("Given", "Words")), "{what}: {said:?}");
        }
    }
}

/// Nobody gave one: the made title is on both, and typing on, after a
/// round took it, changes it on both.
#[test]
fn a_made_title_reaches_a_note_that_never_had_one() {
    let (phone, mac, pt, uid) = untitled();
    for t in ["Rust", "Rust is", "Rust is fun"] {
        mac.made(&uid, t);
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
        assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), (t, t));
        assert_eq!(mac.waiting(), 0);
    }
    // And a device that comes later has it.
    let new = engine("made-new");
    new.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-b"))?)).unwrap();
    new.sync_via(&FakeTransport::new(mac.t.hub.clone()), true, 800).unwrap();
    assert_eq!(title(&new, &uid), "Rust is fun");
    // A person's edit of it wins, at any time.
    later();
    phone.rename(uid.clone(), "Mine".into()).unwrap();
    later();
    mac.made(&uid, "Rust is fun!");
    phone.sync_via(&pt, true, 800).unwrap();
    for _ in 0..2 {
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
    }
    assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), ("Mine", "Mine"));
}

/// A title deleted on the phone, that the Mac knows of: a made one takes
/// its place on both. One the Mac doesn't know of yet: the delete is a
/// person's and later, so it wins, and the next words make one.
#[test]
fn a_made_title_after_one_deleted_elsewhere() {
    for known in [true, false] {
        let (phone, mac, pt, uid) = untitled();
        mac.made(&uid, "Old");
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
        later();
        phone.rename(uid.clone(), String::new()).unwrap();
        phone.sync_via(&pt, true, 800).unwrap();
        if known {
            mac.sync();
        }
        later();
        mac.made(&uid, "New");
        for _ in 0..2 {
            mac.sync();
            phone.sync_via(&pt, true, 800).unwrap();
        }
        let want = if known { "New" } else { "" };
        assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), (want, want), "known: {known}");
        mac.made(&uid, "Newer");
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
        assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), ("Newer", "Newer"), "known: {known}");
    }
}

/// Two Macs each made one: they come to rest on the same.
#[test]
fn two_made_titles_come_to_rest() {
    let (phone, mac, pt, uid) = untitled();
    let other = Mac::new(&mac.t.hub, "lib-b");
    other.sync();
    mac.made(&uid, "From here");
    later();
    other.made(&uid, "From there");
    for _ in 0..2 {
        mac.sync();
        other.sync();
        phone.sync_via(&pt, true, 800).unwrap();
    }
    let all = [mac.title(&uid), other.title(&uid), title(&phone, &uid)];
    assert!(all.iter().all(|t| *t == all[0]) && all[0].starts_with("From "), "{all:?}");
    assert_eq!((mac.waiting(), other.waiting()), (0, 0));
}

/// The made title taken away with the words (undo): a title given
/// meanwhile isn't emptied by that.
#[test]
fn taking_a_made_title_away_doesnt_empty_a_given_one() {
    let (phone, mac, pt, uid) = untitled();
    mac.made(&uid, "Words");
    mac.sync();
    phone.rename(uid.clone(), "Given".into()).unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    later();
    mac.made(&uid, "");
    for _ in 0..2 {
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
    }
    assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), ("Given", "Given"));
}

/// Deleted and brought back, then named from its words: the others have
/// its title at the restore's clock, and take the made one too. Also when
/// an older build brought it back, that left the clock here as it was.
#[test]
fn a_made_title_after_a_restore_reaches_the_others() {
    for older in [false, true] {
        let (phone, mac, pt, uid) = untitled();
        let id: i64 = mac.conn.query_row("SELECT id FROM cards WHERE uid = ?", [&uid], |r| r.get(0)).unwrap();
        let had: String = mac.conn.query_row("SELECT title_hlc FROM note_sync WHERE uid = ?", [&uid], |r| r.get(0)).unwrap();
        let mut lib = read_library(&mac.conn).unwrap();
        lib.remove(DocId(id as u64));
        save_changes_in(&mac.conn, &mut lib, learning_skills_store::now()).unwrap();
        later();
        learning_skills_store::trash::restore(&mac.conn, &uid, learning_skills_store::now_ms()).unwrap();
        if older {
            mac.conn.execute("UPDATE note_sync SET title_hlc = ? WHERE uid = ?", [&had, &uid]).unwrap();
        }
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
        later();
        mac.made(&uid, "Words");
        mac.sync();
        phone.sync_via(&pt, true, 800).unwrap();
        assert_eq!((mac.title(&uid).as_str(), title(&phone, &uid).as_str()), ("Words", "Words"), "older: {older}");
    }
}

/// Typed on while a round reads and sends: the last words get there, not
/// the ones the round had read before them.
#[test]
fn words_typed_while_a_round_sends_get_there() {
    let hub = learning_skills_hub::testing::fake_hub("lib-b");
    let dir = std::env::temp_dir().join(format!("lsk-made-title-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("made.db");
    let conn = learning_skills_store::open_at(&path).unwrap();
    log::enable_sync(&conn, Some("lib-b")).unwrap();
    let mac = Mac { conn, t: FakeTransport::new(hub.clone()) };
    let other = Mac::new(&hub, "lib-b");
    let uid = mac.create("", "words");
    mac.sync();
    // The app's saves have a connection of their own, and are tried again
    // when the round is just writing; so is a round.
    let (typed, note) = (path.clone(), uid.clone());
    let (go, wait) = std::sync::mpsc::channel::<usize>();
    let (done, ended) = std::sync::mpsc::channel::<()>();
    let typing = std::thread::spawn(move || {
        let conn = learning_skills_store::open_at(&typed).unwrap();
        let id: i64 = conn.query_row("SELECT id FROM cards WHERE uid = ?", [&note], |r| r.get(0)).unwrap();
        for n in wait {
            for k in 0..4 {
                let tried = (0..1000).any(|_| {
                    let mut lib = read_library(&conn).unwrap();
                    let title = format!("Words {n} {k}");
                    lib.set_automatic_title(DocId(id as u64), title.as_str());
                    lib.set_title(DocId(id as u64), title);
                    save_changes_in(&conn, &mut lib, learning_skills_store::now()).is_ok()
                });
                assert!(tried);
            }
            done.send(()).unwrap();
        }
    });
    for n in 0..60 {
        go.send(n).unwrap();
        while ended.try_recv().is_err() {
            let _ = learning_skills_sync::sync_once(&mac.conn, &mac.t);
        }
        mac.sync();
        other.sync();
        let want = format!("Words {n} 3");
        assert_eq!((mac.title(&uid), other.title(&uid)), (want.clone(), want));
    }
    drop(go);
    typing.join().unwrap();
    drop(mac);
    let _ = std::fs::remove_dir_all(&dir);
}
