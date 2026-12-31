//! A library that moved to an account, opened by a Robora that knows
//! nothing of it (server.md §3.4): notes open and save, its hub takes no
//! change, and a phone's changes stay waiting on the phone.
//!
//! Only what the code before the move has is used here, so this very file
//! also runs in a copy of an older tree: that's the check on a real older
//! Robora (`the_marks_are_the_ones_a_move_leaves`, in `hub`, pins that the
//! marks below are what a move leaves).

use learning_skills_core::format::markdown::from_markdown;
use learning_skills_hub::{Hub, LocalWithAssets, SqliteStorage};
use learning_skills_net::{HttpTransport, HubServer, Options, pair};
use learning_skills_store::{log, open_at, read_library, save_changes_in};
use learning_skills_sync::sync_once;
use rusqlite::Connection;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MARKS: &str = include_str!("data/moved-library.sql");

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir() -> Dir {
    let d = std::env::temp_dir().join(format!("lsa-moved-{}-{}", std::process::id(), learning_skills_store::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn write(conn: &Connection, title: &str, text: &str) {
    let mut lib = read_library(conn).unwrap();
    let old = lib.roots().iter().copied().find(|&id| lib.get(id).unwrap().title.text == title);
    let id = old.unwrap_or_else(|| lib.add_for_tests(title, None));
    lib.get_mut(id).unwrap().blocks = from_markdown(text);
    lib.mark_dirty(id);
    save_changes_in(conn, &mut lib, 2).unwrap();
}

fn text_of(conn: &Connection, title: &str) -> String {
    let lib = read_library(conn).unwrap();
    let id = lib.roots().iter().copied().find(|&id| lib.get(id).unwrap().title.text == title).expect("the note");
    lib.get(id).unwrap().blocks.iter().map(|b| b.text.text.clone()).collect::<Vec<_>>().join("\n")
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn mac_round(conn: &Connection, db: &Path) -> bool {
    let hub = Arc::new(Mutex::new(Hub::new(Box::new(SqliteStorage::open(db).unwrap()), "local", &log::library_id(conn))));
    sync_once(conn, &LocalWithAssets { hub, assets: db.with_file_name("assets") }).is_ok()
}

#[test]
fn a_moved_library_still_opens_and_saves_and_its_hub_takes_nothing() {
    let d = dir();
    let db = d.0.join("library.db");
    let mac = open_at(&db).unwrap();
    log::enable_sync(&mac, None).unwrap();
    write(&mac, "SYNC TEST a", "before the move");
    assert!(mac_round(&mac, &db));
    let serve = || {
        let mut o = Options::new(db.clone(), "Test Mac", "hub-1", &log::library_id(&mac));
        o.bind = IpAddr::V4(Ipv4Addr::LOCALHOST);
        o.advertise = false;
        HubServer::start(o).unwrap()
    };
    let server = serve();
    let phone = learning_skills_store::open_in_memory().unwrap();
    let paired = pair(&format!("127.0.0.1:{}", server.port), &server.new_code(), "phone", "iPhone").unwrap();
    log::enable_sync(&phone, Some(&paired.library_id)).unwrap();
    sync_once(&phone, &HttpTransport::new(&format!("127.0.0.1:{}", server.port), &paired.token)).unwrap();
    server.stop();
    let rows = count(&mac, "SELECT count(*) FROM hub_log");
    drop(mac);

    // Moved, by a newer Robora.
    Connection::open(&db).unwrap().execute_batch(MARKS).unwrap();

    let mac = open_at(&db).unwrap();
    assert_eq!(text_of(&mac, "SYNC TEST a"), "before the move");
    write(&mac, "SYNC TEST a", "edited after");
    write(&mac, "SYNC TEST new", "made after");
    assert!(!mac_round(&mac, &db), "its own round says so");
    assert_eq!(count(&mac, "SELECT count(*) FROM hub_log"), rows);
    assert!(count(&mac, "SELECT count(*) FROM pending_changes WHERE pushed = 0") > 0, "its changes wait too");

    let serve = {
        let mut o = Options::new(db.clone(), "Test Mac", "hub-1", &log::library_id(&mac));
        o.bind = IpAddr::V4(Ipv4Addr::LOCALHOST);
        o.advertise = false;
        HubServer::start(o).unwrap()
    };
    write(&phone, "SYNC TEST a", "the phone's words");
    let waiting = count(&phone, "SELECT count(*) FROM pending_changes WHERE pushed = 0");
    assert!(waiting > 0);
    for _ in 0..2 {
        assert!(sync_once(&phone, &HttpTransport::new(&format!("127.0.0.1:{}", serve.port), &paired.token)).is_err());
    }
    assert_eq!(count(&phone, "SELECT count(*) FROM pending_changes WHERE pushed = 0"), waiting);
    assert_eq!(count(&mac, "SELECT count(*) FROM hub_log"), rows);
    assert_eq!(text_of(&phone, "SYNC TEST a"), "the phone's words");
    serve.stop();
    drop(mac);
    let mac = open_at(&db).unwrap();
    assert_eq!((text_of(&mac, "SYNC TEST a").as_str(), text_of(&mac, "SYNC TEST new").as_str()), ("edited after", "made after"));
}
