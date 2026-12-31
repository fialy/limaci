//! What a pushed change's `library_id` does today (made-up data only):
//! the hub files a change under its own library, the one its token was
//! given for, and never reads the change's own (docs/design/
//! library-id-check.md). So the device checks: pairing with a Mac that
//! has another library is refused (`pair_library`).

use super::*;
use learning_skills_net::{HubServer, Options};
use learning_skills_sync::Change;

/// A Mac's hub on loopback over its own made-up library.
fn hub(name: &str) -> (HubServer, String) {
    hub_of(name, None)
}

/// The same, with library id `library` (`None`: a new one).
fn hub_of(name: &str, library: Option<&str>) -> (HubServer, String) {
    hub_named(name, library, None)
}

/// The same, calling itself `hub_id` (`None`: a new one).
fn hub_named(name: &str, library: Option<&str>, hub_id: Option<&str>) -> (HubServer, String) {
    let dir = std::env::temp_dir().join(format!("lsa-libid-{name}-{}-{}", std::process::id(), learning_skills_core::block::random_block_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("library.db");
    let conn = open_at(&path).unwrap();
    log::enable_sync(&conn, library).unwrap();
    let library = log::library_id(&conn);
    let mut o = Options::new(path, "Test Mac", &hub_id.map_or_else(log::new_uid, str::to_string), &library);
    o.bind = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
    o.advertise = false;
    o.tls = Some(learning_skills_net::TlsOptions::new(dir.join("hub-key.der")));
    (HubServer::start(o).unwrap(), library)
}

/// The libraries the changes on a hub say they're from.
fn stamped(server: &HubServer) -> Vec<String> {
    let (rows, _) = server.hub().lock().unwrap().pull_rows(None, 1000).unwrap();
    let mut ids: Vec<String> = rows.iter().map(|(_, json)| serde_json::from_str::<serde_json::Value>(json).unwrap()["library_id"].as_str().unwrap().to_string()).collect();
    ids.sort();
    ids.dedup();
    ids
}

#[test]
fn the_hub_takes_a_change_stamped_with_another_library() {
    let mut hub = learning_skills_hub::Hub::in_memory("library-a");
    let c = Change::new("c1".into(), "dev".into(), "Phone".into(), "0000000000000001.000000.dev".into(), "library-b".into(), learning_skills_store::change::Op::NoteRenamed { uid: "u1".into(), title: "SYNC TEST".into() });
    let r = hub.push(&[c]).unwrap();
    assert!(r.stale.is_empty(), "nothing refused");
    let (rows, _) = hub.pull_rows(None, 10).unwrap();
    assert_eq!(rows.len(), 1, "taken into library-a's log");
    assert!(rows[0].1.contains("\"library_id\":\"library-b\""), "and kept as it came: {}", rows[0].1);
}

/// All of a device's `meta` and what it has waiting, to compare.
#[allow(clippy::type_complexity)]
fn state(e: &Engine) -> (Vec<(String, String)>, Vec<(String, i64, i64)>) {
    e.with(|s| {
        let meta = s.conn.prepare("SELECT key, value FROM meta ORDER BY key")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let pending = s
            .conn
            .prepare("SELECT change_id, sent, pushed FROM pending_changes ORDER BY change_id")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        Ok((meta, pending))
    })
    .unwrap()
}

fn rows_on(server: &HubServer) -> usize {
    server.hub().lock().unwrap().pull_rows(None, 1000).unwrap().0.len()
}

fn library_of(e: &Engine) -> String {
    e.with(|s| Ok(log::library_id(&s.conn))).unwrap()
}

/// A Mac with another library is refused, by code and by link, before
/// anything here changes or a note goes; the device goes on syncing with
/// its own Mac.
#[test]
fn a_mac_with_another_library_is_refused_and_nothing_changes() {
    let (a, lib_a) = hub("a");
    let (b, lib_b) = hub("b");
    assert_ne!(lib_a, lib_b);
    let phone = crate::blocks_tests::engine("libid-phone");
    let own = phone.pair("127.0.0.1".into(), a.port, a.new_code()).unwrap();
    phone.create_note(None, "SYNC TEST on A".into()).unwrap();
    phone.sync_once("127.0.0.1".into(), a.port, own.token.clone(), true, 400).unwrap();
    phone.create_note(None, "SYNC TEST waiting".into()).unwrap();
    let (before, on_b) = (state(&phone), rows_on(&b));

    let refused = |r: Result<(), EngineError>| match r {
        Err(EngineError::Other { message }) => assert_eq!(message, crate::pair_library::ANOTHER_LIBRARY),
        r => panic!("{r:?}"),
    };
    refused(phone.pair("127.0.0.1".into(), b.port, b.new_code()).map(|_| ()));
    assert_eq!(state(&phone), before, "by code");
    let (link, _) = b.new_pair_link("127.0.0.1").unwrap();
    refused(phone.pair_with_link(link).map(|_| ()));
    assert_eq!(state(&phone), before, "by link");
    assert_eq!(rows_on(&b), on_b, "nothing sent");

    let r = phone.sync_once("127.0.0.1".into(), a.port, own.token, true, 400).unwrap();
    assert!(r.pushed > 0, "its own Mac takes what waited: {r:?}");
    assert_eq!(stamped(&a), [lib_a]);
}

/// A Mac with another library is refused though it calls itself by the
/// name and the hub id of the one this device syncs with: another key, the
/// same words. Nothing of this device's reaches it.
#[test]
fn a_mac_that_claims_to_be_the_paired_one_is_refused_too() {
    let (a, lib_a) = hub("claimed");
    let phone = crate::blocks_tests::engine("libid-claimed");
    let p = phone.pair("127.0.0.1".into(), a.port, a.new_code()).unwrap();
    phone.create_note(None, "SYNC TEST mine".into()).unwrap();
    let (b, _) = hub_named("claimant", None, Some(&p.hub_id));
    assert_ne!(a.pin, b.pin, "its own key");
    for by_link in [false, true] {
        let r = if by_link {
            phone.pair_with_link(b.new_pair_link("127.0.0.1").unwrap().0).map(drop)
        } else {
            phone.pair("127.0.0.1".into(), b.port, b.new_code()).map(drop)
        };
        assert!(matches!(&r, Err(EngineError::Other { message }) if message == pair_library::ANOTHER_LIBRARY), "{r:?}");
    }
    assert!(stamped(&b).is_empty());
    assert_eq!(library_of(&phone), lib_a);
    assert!(phone.sync_once("127.0.0.1".into(), a.port, p.token, true, 400).unwrap().pushed > 0, "its own Mac still works");
}

/// A device that mixed two libraries before the check pairs again with the
/// Mac it syncs with: refused, and the sync it had goes on. Paired for
/// real, the old token stops at the new one's first use.
#[test]
fn a_refused_pairing_leaves_the_sync_that_worked() {
    let (mac, lib) = hub("kept-sync");
    let phone = crate::blocks_tests::engine("libid-kept-sync");
    let port = mac.port;
    let p = phone.pair("127.0.0.1".into(), port, mac.new_code()).unwrap();
    phone.sync_once("127.0.0.1".into(), port, p.token.clone(), true, 400).unwrap();
    let set = |id: &str| phone.with(|s| Ok(learning_skills_store::write_meta_in(&s.conn, log::META_LIBRARY_ID, id)?)).unwrap();
    set("another-library");
    for _ in 0..2 {
        assert!(phone.pair("127.0.0.1".into(), port, mac.new_code()).is_err());
    }
    phone.create_note(None, "SYNC TEST after".into()).unwrap();
    assert!(phone.sync_once("127.0.0.1".into(), port, p.token.clone(), true, 400).unwrap().pushed > 0);

    set(&lib);
    let again = phone.pair("127.0.0.1".into(), port, mac.new_code()).unwrap();
    phone.sync_once("127.0.0.1".into(), port, again.token, true, 400).unwrap();
    assert!(phone.sync_once("127.0.0.1".into(), port, p.token, true, 400).is_err(), "the old token stopped");
}

/// A fresh device takes any library, by code and by link, and the notes
/// written on it before come along.
#[test]
fn a_fresh_device_takes_the_mac_s_library() {
    let (a, lib_a) = hub("fresh");
    for by_link in [false, true] {
        let phone = crate::blocks_tests::engine(if by_link { "libid-fresh-link" } else { "libid-fresh-code" });
        phone.create_note(None, "SYNC TEST before pairing".into()).unwrap();
        let token = if by_link {
            phone.pair_with_link(a.new_pair_link("127.0.0.1").unwrap().0).unwrap().token
        } else {
            phone.pair("127.0.0.1".into(), a.port, a.new_code()).unwrap().token
        };
        assert!(phone.sync_once("127.0.0.1".into(), a.port, token, true, 400).unwrap().pushed > 0);
        assert_eq!(library_of(&phone), lib_a);
    }
}

/// The same library on a new or restored Mac (another hub id) pairs, by
/// code and by link, and gets what it lacks.
#[test]
fn the_same_library_on_another_mac_still_pairs() {
    let (a, lib_a) = hub("first");
    let phone = crate::blocks_tests::engine("libid-same");
    let p = phone.pair("127.0.0.1".into(), a.port, a.new_code()).unwrap();
    phone.create_note(None, "SYNC TEST moves along".into()).unwrap();
    phone.sync_once("127.0.0.1".into(), a.port, p.token, true, 400).unwrap();

    let (b, _) = hub_of("second", Some(&lib_a));
    let p = phone.pair("127.0.0.1".into(), b.port, b.new_code()).unwrap();
    phone.sync_once("127.0.0.1".into(), b.port, p.token, true, 400).unwrap();
    let rows = b.hub().lock().unwrap().pull_rows(None, 1000).unwrap().0;
    assert!(rows.iter().any(|(_, j)| j.contains("SYNC TEST moves along")), "the note went to the new Mac");
    phone.pair_with_link(b.new_pair_link("127.0.0.1").unwrap().0).unwrap();
    assert_eq!(library_of(&phone), lib_a);
}

/// A hub refusing every push for good, as the 409 `wrong_library` that
/// docs/design/library-id-check.md proposes reaches a client from before
/// it (`status_error`'s fallback: `TransportError::Permanent`).
struct RefusesPushes(learning_skills_hub::testing::FakeTransport);

impl learning_skills_sync::Transport for RefusesPushes {
    fn push(&self, _: &[Change]) -> Result<learning_skills_sync::PushResult, learning_skills_sync::TransportError> {
        Err(learning_skills_sync::TransportError::Permanent("HTTP 409: this hub holds another library".into()))
    }
    fn pull(&self, after: Option<u64>, limit: usize) -> Result<learning_skills_sync::PullResult, learning_skills_sync::TransportError> {
        self.0.pull(after, limit)
    }
}

/// What the proposal's step 4 rests on, with today's client: a push the
/// hub refuses for good fails the round, marks nothing pushed, stores
/// nothing on the hub and leaves the cursor; once the hub takes pushes
/// again, everything that waited goes.
#[test]
fn a_push_refused_for_good_marks_nothing_pushed_and_loses_nothing() {
    let (phone, mac, pt, _) = crate::blocks_tests::pair();
    let n = phone.create_note(None, "SYNC TEST wrong library".into()).unwrap();
    phone.set_markdown(n.clone(), "kept until it can go".into()).unwrap();
    let state = |e: &Engine| -> (i64, Option<String>, Option<String>) {
        e.with(|s| {
            let waiting: i64 = s.conn.query_row("SELECT count(*) FROM pending_changes WHERE pushed = 0", [], |r| r.get(0))?;
            Ok((waiting, learning_skills_store::read_meta_in(&s.conn, log::META_CURSOR), learning_skills_store::read_meta_in(&s.conn, log::META_CURSOR_ID)))
        })
        .unwrap()
    };
    let before = state(&phone);
    assert!(before.0 > 0, "the note's changes wait");
    let hub_before = pt.hub.lock().unwrap().pull(None, 10_000).unwrap().changes.len();

    let refusing = RefusesPushes(learning_skills_hub::testing::FakeTransport::new(pt.hub.clone()));
    assert!(phone.sync_via(&refusing, true, 800).is_err(), "the round fails");
    assert_eq!(state(&phone), before, "nothing marked pushed, and the cursor where it was");
    assert_eq!(pt.hub.lock().unwrap().pull(None, 10_000).unwrap().changes.len(), hub_before, "nothing stored");

    phone.sync_via(&pt, true, 800).unwrap();
    assert_eq!(state(&phone).0, 0, "all of it went once the hub took it");
    mac.sync();
    assert_eq!(mac.texts(&n), ["kept until it can go"]);
}

// --- An iPhone's notes on a new Mac (`put_notes_on_other_mac`) ---

/// A Mac: its notes and its hub in one file, as the app has them.
struct NewMac {
    dir: std::path::PathBuf,
    engine: Engine,
    server: HubServer,
}

impl NewMac {
    fn new(name: &str) -> NewMac {
        let dir = std::env::temp_dir().join(format!("lsa-newmac-{name}-{}-{}", std::process::id(), learning_skills_core::block::random_block_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        let engine = Engine::open(path.to_string_lossy().into_owned(), "New Mac".into()).unwrap();
        let library = engine.with(|s| Ok(log::enable_sync(&s.conn, None).map(|()| log::library_id(&s.conn))?)).unwrap();
        let mut o = Options::new(path, "New Mac", &log::new_uid(), &library);
        o.bind = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
        o.advertise = false;
        o.tls = Some(learning_skills_net::TlsOptions::new(dir.join("hub-key.der")));
        NewMac { server: HubServer::start(o).unwrap(), dir, engine }
    }

    /// The Mac's own round, with the hub beside it.
    fn sync(&self) {
        let t = learning_skills_hub::LocalWithAssets { hub: self.server.hub(), assets: self.dir.join("assets") };
        self.engine.sync_via(&t, true, 800).unwrap();
    }
}

fn texts(e: &Engine) -> Vec<(String, String)> {
    let mut all: Vec<_> = e.tree().unwrap().into_iter().map(|n| (n.title, e.markdown(n.uid).unwrap())).collect();
    all.sort();
    all
}

fn note(e: &Engine, title: &str, md: &str) -> String {
    let uid = e.create_note(None, title.into()).unwrap();
    e.set_markdown(uid.clone(), md.into()).unwrap();
    uid
}

/// The Keychain, in memory.
#[derive(Default)]
struct Kept(Mutex<Option<String>>);

impl crate::account::TokenStore for Kept {
    fn get(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value.into());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

/// A phone synced with a Mac that's lost now, one change still waiting:
/// (the phone, its token for the old Mac, the old Mac).
fn phone_of_a_lost_mac(name: &str) -> (Engine, String, HubServer) {
    let (old, _) = hub(name);
    let phone = crate::blocks_tests::engine(&format!("newmac-{name}"));
    let p = phone.pair("127.0.0.1".into(), old.port, old.new_code()).unwrap();
    let uid = note(&phone, "SYNC TEST from the iPhone", "phone words");
    phone.add_picture(uid, None, learning_skills_hub::testing::TINY_PNG.to_vec(), "png".into(), Some("IMG_1".into())).unwrap();
    phone.sync_once("127.0.0.1".into(), old.port, p.token.clone(), true, 400).unwrap();
    note(&phone, "SYNC TEST waiting", "not sent yet");
    (phone, p.token, old)
}

fn refused_as_another(phone: &Engine, mac: &NewMac, by_link: bool) {
    let r = if by_link {
        phone.pair_with_link(mac.server.new_pair_link("127.0.0.1").unwrap().0).map(drop)
    } else {
        phone.pair("127.0.0.1".into(), mac.server.port, mac.server.new_code()).map(drop)
    };
    assert!(matches!(&r, Err(EngineError::Other { message }) if message == pair_library::ANOTHER_LIBRARY), "{r:?}");
    assert!(phone.other_mac_waits());
}

/// By code and by link: the phone's notes and picture, the waiting one
/// too, are on the new Mac, the Mac's own are kept and reach the phone,
/// each once. A phone the Mac had already gets them and isn't cut off, and
/// a second phone of the lost library makes the same choice.
#[test]
fn an_iphone_s_notes_go_on_a_new_mac_and_the_mac_s_own_stay() {
    for by_link in [false, true] {
        let name = if by_link { "all-link" } else { "all-code" };
        let (phone, _, old) = phone_of_a_lost_mac(name);
        let second = crate::blocks_tests::engine(&format!("newmac-second-{name}"));
        let sp = second.pair("127.0.0.1".into(), old.port, old.new_code()).unwrap();
        second.sync_once("127.0.0.1".into(), old.port, sp.token, true, 400).unwrap();
        note(&second, "SYNC TEST second iPhone", "its own words");

        let mac = NewMac::new(name);
        note(&mac.engine, "SYNC TEST on the Mac", "mac words");
        mac.sync();
        let known = crate::blocks_tests::engine(&format!("newmac-known-{name}"));
        let kp = known.pair("127.0.0.1".into(), mac.server.port, mac.server.new_code()).unwrap();

        refused_as_another(&phone, &mac, by_link);
        let got = phone.put_notes_on_other_mac(&Kept::default()).unwrap();
        assert!(!phone.other_mac_waits());
        assert_eq!(library_of(&phone), library_of(&mac.engine));
        assert_eq!(phone.hub_pinned().unwrap(), by_link);
        refused_as_another(&second, &mac, by_link);
        let sgot = second.put_notes_on_other_mac(&Kept::default()).unwrap();
        for _ in 0..3 {
            phone.sync_once("127.0.0.1".into(), mac.server.port, got.token.clone(), true, 400).unwrap();
            second.sync_once("127.0.0.1".into(), mac.server.port, sgot.token.clone(), true, 400).unwrap();
            mac.sync();
            known.sync_once("127.0.0.1".into(), mac.server.port, kp.token.clone(), true, 400).unwrap();
        }
        let all = texts(&mac.engine);
        let titles: Vec<&str> = all.iter().map(|n| n.0.as_str()).collect();
        assert_eq!(titles, ["SYNC TEST from the iPhone", "SYNC TEST on the Mac", "SYNC TEST second iPhone", "SYNC TEST waiting"], "{name}");
        for d in [&phone, &second, &known] {
            assert_eq!(texts(d), all, "{name}");
        }
        let words = format!("{all:?}");
        for w in ["phone words", "mac words", "not sent yet", "its own words"] {
            assert_eq!(words.matches(w).count(), 1, "{w}: {words}");
        }
        let pictures = std::fs::read_dir(mac.dir.join("assets")).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")).count();
        assert_eq!(pictures, 1, "the picture the old Mac had is on the new one");
        // The old Mac, back again: another library now.
        let r = phone.pair("127.0.0.1".into(), old.port, old.new_code());
        assert!(matches!(&r, Err(EngineError::Other { message }) if message == pair_library::ANOTHER_LIBRARY), "{r:?}");
        let _ = std::fs::remove_dir_all(&mac.dir);
    }
}

/// Two phones of a lost Mac changed the same table apart, then both put
/// their notes on the new one: every word of both is on every device. In
/// one table, if the version they agreed on is the one the note was made
/// with; edited since, the new Mac never had that version, so the second
/// phone's table stands below the first's, marked, as a paragraph's would.
#[test]
fn a_table_two_phones_changed_apart_is_whole_on_the_new_mac() {
    let table = |apples: &str, bread: &str, milk: &str| format!("| Item | Count |\n|---|---|\n| {apples} | 3 |\n| {bread} | 1 |\n| {milk} | 2 |");
    for edited_since in [false, true] {
        let name = format!("table-{edited_since}");
        let (old, _) = hub(&name);
        let phones = [1, 2].map(|i| crate::blocks_tests::engine(&format!("newmac-{name}-{i}")));
        let tokens = [0, 1].map(|i| phones[i].pair("127.0.0.1".into(), old.port, old.new_code()).unwrap().token);
        let sync = |port: u16, tokens: &[String; 2]| {
            for (p, t) in phones.iter().zip(tokens) {
                p.sync_once("127.0.0.1".into(), port, t.clone(), true, 400).unwrap();
            }
        };
        let uid = note(&phones[0], "SYNC TEST table", &table("apples", "bread", "milk"));
        sync(old.port, &tokens);
        let milk = if edited_since { "oat milk" } else { "milk" };
        if edited_since {
            phones[0].set_markdown(uid.clone(), table("apples", "bread", milk)).unwrap();
            sync(old.port, &tokens);
        }
        phones[0].set_markdown(uid.clone(), table("red apples", "white bread", milk)).unwrap();
        phones[1].set_markdown(uid.clone(), table("green apples", "bread", milk)).unwrap();
        let mac = NewMac::new(&name);
        let tokens = [0, 1].map(|i| {
            refused_as_another(&phones[i], &mac, true);
            phones[i].put_notes_on_other_mac(&Kept::default()).unwrap().token
        });
        for _ in 0..3 {
            sync(mac.server.port, &tokens);
            mac.sync();
        }
        let all = texts(&mac.engine);
        assert_eq!(all.len(), 1);
        assert_eq!([texts(&phones[0]), texts(&phones[1])], [all.clone(), all.clone()]);
        let body = &all[0].1;
        for w in ["red apples", "green apples", "white bread", milk, "also edited on"] {
            assert!(body.contains(w), "{w}: {body}");
        }
        assert_eq!(body.matches("Item").count(), if edited_since { 2 } else { 1 }, "{name}: {body}");
        let _ = std::fs::remove_dir_all(&mac.dir);
    }
}

/// Left at the question: nothing went to that Mac, nothing here changed,
/// and the old pairing works. The answer isn't good for a later choice.
#[test]
fn a_person_who_says_no_keeps_the_pairing_they_had() {
    let (phone, token, old) = phone_of_a_lost_mac("no");
    let mac = NewMac::new("no");
    let before = (state(&phone), texts(&phone));
    refused_as_another(&phone, &mac, true);
    assert_eq!((state(&phone), texts(&phone)), before);
    // A later code that's no good: what waits isn't taken for its Mac.
    assert!(phone.pair_with_link("robora://nothing".into()).is_err());
    assert!(!phone.other_mac_waits());
    refused_as_another(&phone, &mac, true);
    phone.leave_other_mac();
    assert!(!phone.other_mac_waits());
    assert!(matches!(phone.put_notes_on_other_mac(&Kept::default()), Err(EngineError::CodeExpired)));
    assert_eq!((state(&phone), texts(&phone)), before);
    assert_eq!(rows_on(&mac.server), 0);
    assert!(phone.sync_once("127.0.0.1".into(), old.port, token, true, 400).unwrap().pushed > 0);
    let _ = std::fs::remove_dir_all(&mac.dir);
}

/// Stopped after the choice and before the token was kept, or halfway
/// through sending: paired again, it goes on, and every note is there once.
#[test]
fn a_stop_halfway_is_gone_on_with() {
    let (phone, _, _old) = phone_of_a_lost_mac("stop");
    for i in 0..5 {
        note(&phone, &format!("SYNC TEST {i}"), "words");
    }
    let mac = NewMac::new("stop");
    note(&mac.engine, "SYNC TEST on the Mac", "mac words");
    mac.sync();
    refused_as_another(&phone, &mac, true);
    // Its token never reached the Keychain.
    drop(phone.put_notes_on_other_mac(&Kept::default()).unwrap());
    let got = phone.pair_with_link(mac.server.new_pair_link("127.0.0.1").unwrap().0).unwrap();
    // The connection goes after the first push it took: heard, not answered.
    let http = HttpTransport::pinned(&format!("127.0.0.1:{}", got.port), &got.token, &mac.server.pin.unwrap());
    let cut = CutAfterPush(http, std::sync::atomic::AtomicBool::new(false));
    let rows = rows_on(&mac.server);
    assert!(phone.sync_via(&cut, true, 400).is_err());
    assert!(rows_on(&mac.server) > rows, "the push was heard");
    for _ in 0..3 {
        phone.sync_once("127.0.0.1".into(), mac.server.port, got.token.clone(), true, 400).unwrap();
        mac.sync();
    }
    assert_eq!(texts(&mac.engine).len(), 8);
    assert_eq!(texts(&mac.engine), texts(&phone));
    let _ = std::fs::remove_dir_all(&mac.dir);
}

struct CutAfterPush(HttpTransport, std::sync::atomic::AtomicBool);

impl learning_skills_sync::Transport for CutAfterPush {
    fn push(&self, c: &[Change]) -> Result<learning_skills_sync::PushResult, TransportError> {
        if !self.1.swap(true, std::sync::atomic::Ordering::SeqCst) {
            self.0.push(c)?;
        }
        Err(TransportError::Offline)
    }
    fn pull(&self, after: Option<u64>, limit: usize) -> Result<learning_skills_sync::PullResult, TransportError> {
        self.0.pull(after, limit)
    }
}

/// A phone signed in to an account, and a Mac whose notes moved to one:
/// refused, and nothing changes on either.
#[test]
fn an_account_on_either_side_refuses() {
    let (phone, token, old) = phone_of_a_lost_mac("account");
    let mac = NewMac::new("account");
    note(&mac.engine, "SYNC TEST on the Mac", "mac words");
    mac.sync();
    refused_as_another(&phone, &mac, false);
    let before = state(&phone);
    let kept = Kept::default();
    let mut account = crate::account::Saved { server: "https://sync.example".into(), user_id: "u".into(), library_id: library_of(&phone), token: Some("t".into()), leaving: None };
    *kept.0.lock().unwrap() = Some(account.to_json());
    let says = |r: Result<PairLinkResult, EngineError>, words: &str| assert!(matches!(&r, Err(EngineError::Other { message }) if message.contains(words)), "{words}: {r:?}");
    says(phone.put_notes_on_other_mac(&kept), "syncs through your account");
    account.token = None;
    *kept.0.lock().unwrap() = Some(account.to_json());
    let rows = rows_on(&mac.server);
    mac.engine
        .with(|s| {
            learning_skills_hub::moving::close(&s.conn, "https://sync.example")?;
            Ok(learning_skills_hub::moving::moved(&s.conn)?)
        })
        .unwrap();
    says(phone.put_notes_on_other_mac(&kept), "moved its notes to an account");
    assert_eq!((state(&phone), rows_on(&mac.server)), (before, rows));
    assert!(phone.sync_once("127.0.0.1".into(), old.port, token, true, 400).unwrap().pushed > 0, "its own Mac still works");
    let _ = std::fs::remove_dir_all(&mac.dir);
}

/// A round that was waiting with the old Mac's address and token goes
/// nowhere: the notes here belong to the new Mac's library now.
#[test]
fn a_round_that_waited_sends_nothing_to_the_old_mac() {
    let (phone, token, old) = phone_of_a_lost_mac("waited");
    let library = library_of(&phone);
    let mac = NewMac::new("waited");
    refused_as_another(&phone, &mac, false);
    phone.put_notes_on_other_mac(&Kept::default()).unwrap();
    let rows = rows_on(&old);
    let t = HttpTransport::new(&format!("127.0.0.1:{}", old.port), &token);
    assert!(matches!(phone.sync_via_for(&t, &library, true, 400), Err(EngineError::Offline)));
    assert_eq!(rows_on(&old), rows);
    let _ = std::fs::remove_dir_all(&mac.dir);
}

/// One change at a time, `n` times, then no connection.
struct FewPulls(HttpTransport, std::sync::atomic::AtomicUsize);

impl learning_skills_sync::Transport for FewPulls {
    fn push(&self, _: &[Change]) -> Result<learning_skills_sync::PushResult, TransportError> {
        Err(TransportError::Offline)
    }
    fn pull(&self, after: Option<u64>, _: usize) -> Result<learning_skills_sync::PullResult, TransportError> {
        if self.1.try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |n| n.checked_sub(1)).is_err() {
            return Err(TransportError::Offline);
        }
        self.0.pull(after, 1)
    }
}

/// The phone was reading the old Mac's log again (it had gone back) when
/// that Mac was lost: the new Mac's is read from its own start, and what
/// was agreed about each note before isn't forgotten.
#[test]
fn a_start_over_with_the_old_mac_begins_again_with_the_new_one() {
    let (phone, token, old) = phone_of_a_lost_mac("halfway");
    for i in 0..3 {
        note(&phone, &format!("SYNC TEST {i}"), "words");
    }
    phone.sync_once("127.0.0.1".into(), old.port, token.clone(), true, 400).unwrap();
    let agreed = || phone.with(|s| Ok(s.conn.query_row("SELECT count(*) FROM restate_mine", [], |r| r.get::<_, i64>(0))?)).unwrap();
    let cursor = || phone.with(|s| Ok(learning_skills_store::read_meta_in(&s.conn, log::META_CURSOR))).unwrap();
    phone.with(|s| Ok(learning_skills_sync::start_over_with(&s.conn, "the-old-mac")?)).unwrap();
    let all = agreed();
    assert_eq!(all, 5);
    let few = FewPulls(HttpTransport::new(&format!("127.0.0.1:{}", old.port), &token), 2.into());
    assert!(phone.sync_via(&few, true, 400).is_err());
    assert!(cursor().is_some(), "part of the old log was read");

    let mac = NewMac::new("halfway");
    note(&mac.engine, "SYNC TEST on the Mac", "mac words");
    mac.sync();
    refused_as_another(&phone, &mac, false);
    let got = phone.put_notes_on_other_mac(&Kept::default()).unwrap();
    assert_eq!((cursor(), agreed()), (None, all));
    for _ in 0..3 {
        phone.sync_once("127.0.0.1".into(), mac.server.port, got.token.clone(), true, 400).unwrap();
        mac.sync();
    }
    assert_eq!(texts(&mac.engine).len(), 6);
    assert_eq!(texts(&mac.engine), texts(&phone));
    let _ = std::fs::remove_dir_all(&mac.dir);
}

/// A locked note is locked on the new Mac too, and one deleted on the phone
/// before isn't there. After ten minutes the question is asked anew.
#[test]
fn locks_go_along_deleted_notes_dont_and_the_answer_ages() {
    let (phone, _, _old) = phone_of_a_lost_mac("locks");
    let locked = note(&phone, "SYNC TEST locked", "for no AI");
    phone.set_tree_locked(locked.clone(), true).unwrap();
    let gone = note(&phone, "SYNC TEST gone", "deleted before");
    phone.delete(gone).unwrap();
    let mac = NewMac::new("locks");
    refused_as_another(&phone, &mac, false);
    if let Some(long_ago) = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(601)) {
        phone.other_mac.lock().unwrap().as_mut().unwrap().at = long_ago;
        assert!(!phone.other_mac_waits());
        assert!(matches!(phone.put_notes_on_other_mac(&Kept::default()), Err(EngineError::CodeExpired)));
        refused_as_another(&phone, &mac, false);
    }
    let got = phone.put_notes_on_other_mac(&Kept::default()).unwrap();
    for _ in 0..3 {
        phone.sync_once("127.0.0.1".into(), mac.server.port, got.token.clone(), true, 400).unwrap();
        mac.sync();
    }
    assert_eq!(mac.engine.locked_notes().unwrap(), [locked]);
    let titles: Vec<String> = texts(&mac.engine).into_iter().map(|n| n.0).collect();
    assert_eq!(titles, ["SYNC TEST from the iPhone", "SYNC TEST locked", "SYNC TEST waiting"]);
    let _ = std::fs::remove_dir_all(&mac.dir);
}

/// The app's Keychain, in memory.
struct Account(std::sync::Mutex<Option<String>>);

impl crate::account::TokenStore for Account {
    fn get(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value.into());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

/// A round goes to the place this library was last joined to, whatever is
/// still in the Keychain from before.
#[test]
fn an_old_pairing_is_never_synced_with_after_another_place() {
    use crate::sync_place::SyncPlace;
    let none = Account(Default::default());
    let phone = crate::blocks_tests::engine("place-phone");
    assert_eq!(phone.sync_place(&none, None).unwrap(), SyncPlace::Nowhere);
    let (a, lib) = hub("place-a");
    let own = phone.pair("127.0.0.1".into(), a.port, a.new_code()).unwrap();
    let place = |t: &Account, hub: Option<&str>| phone.sync_place(t, hub.map(String::from)).unwrap();
    assert_eq!(place(&none, Some(&own.hub_id)), SyncPlace::Mac);
    assert_eq!(place(&none, None), SyncPlace::Nowhere, "removed here");

    // Signed in: the server is the hub now, the old pairing still kept.
    phone.with(|s| Ok(learning_skills_store::write_meta_in(&s.conn, log::META_HUB_ID, "server-1")?)).unwrap();
    let saved = |library: &str, token: Option<&str>| {
        let a = crate::account::Saved { server: "https://sync.example.org".into(), user_id: "u1".into(), library_id: library.into(), token: token.map(String::from), leaving: None };
        Account(std::sync::Mutex::new(Some(a.to_json())))
    };
    assert_eq!(place(&saved(&lib, Some("t")), Some(&own.hub_id)), SyncPlace::Account);
    assert_eq!(place(&saved(&lib, None), Some(&own.hub_id)), SyncPlace::SignedOut);
    assert_eq!(place(&saved("another-library", Some("t")), None), SyncPlace::Nowhere);
    // Back with the Mac: the account is out of it, though still signed in.
    let again = phone.pair("127.0.0.1".into(), a.port, a.new_code()).unwrap();
    assert_eq!(place(&saved(&lib, Some("t")), Some(&again.hub_id)), SyncPlace::Mac);
    // That Mac removed later: not "signed out" of an account they left.
    let left = saved(&lib, None);
    phone.forget_account(&left).unwrap();
    assert_eq!(place(&left, None), SyncPlace::Nowhere);

    // Its notes put on another Mac, and the app stopped before it kept that.
    let (b, _) = hub("place-b");
    assert!(phone.pair("127.0.0.1".into(), b.port, b.new_code()).is_err());
    let new = phone.put_notes_on_other_mac(&none).unwrap();
    assert_eq!(place(&none, Some(&again.hub_id)), SyncPlace::PairAgain, "never the old Mac, with the other library");
    assert_eq!(place(&none, Some(&new.hub_id)), SyncPlace::Mac);
}
