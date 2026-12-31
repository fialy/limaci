//! Hidden authors: kept here, and brought together with the account's
//! list. The server is a fake that keeps a list; every library here is
//! temporary.

use super::account::TokenStore;
use super::pack_hidden::*;
use super::pack_server::{PackServer, PackServerError};
use super::*;
use learning_skills_net::packs::{Detail, Downloaded, Found, Hidden, Mine, PackError, PacksApi, Published, Search};
use rusqlite::Connection;
use std::sync::{Arc, Mutex};

const ANA: &str = "au_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BEN: &str = "au_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CAT: &str = "au_cccccccccccccccccccccccccccccccc";
const SERVER: &str = "https://packs.example.org";

fn library() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT)").unwrap();
    c
}

fn names(c: &Connection) -> Vec<String> {
    hidden(c).into_iter().map(|h| h.name).collect()
}

/// The account's list on the server.
#[derive(Default)]
struct List {
    rows: Vec<Hidden>,
    /// The most it takes.
    room: Option<usize>,
    /// How many more changes it takes before it asks for a pause.
    calls: Option<usize>,
    down: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<List>>);

impl Fake {
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().rows.iter().map(|h| h.name.clone()).collect()
    }
    fn up(&self) -> Result<std::sync::MutexGuard<'_, List>, PackError> {
        let l = self.0.lock().unwrap();
        if l.down { Err(PackError::Offline) } else { Ok(l) }
    }
}

impl PacksApi for Fake {
    fn search(&self, _: &Search) -> Result<Found, PackError> {
        unreachable!()
    }
    fn detail(&self, _: &str, _: Option<&str>) -> Result<Detail, PackError> {
        unreachable!()
    }
    fn download(&self, _: &str, _: u32, _: Option<&str>) -> Result<Downloaded, PackError> {
        unreachable!()
    }
    fn publish(&self, _: &str, _: Option<&str>, _: &[u8], _: &str) -> Result<Published, PackError> {
        unreachable!()
    }
    fn unpublish(&self, _: &str, _: &str) -> Result<(), PackError> {
        unreachable!()
    }
    fn mine(&self, _: &str) -> Result<Mine, PackError> {
        unreachable!()
    }
    fn report(&self, _: &str, _: &str, _: &str, _: &str) -> Result<(), PackError> {
        unreachable!()
    }
    fn hidden(&self, _: &str) -> Result<Vec<Hidden>, PackError> {
        Ok(self.up()?.rows.clone())
    }
    fn hide(&self, _: &str, h: &Hidden) -> Result<(), PackError> {
        let mut l = self.up()?;
        match &mut l.calls {
            Some(0) => return Err(PackError::RetryLater),
            Some(n) => *n -= 1,
            None => {}
        }
        if l.rows.iter().any(|r| r.author_id == h.author_id) {
            return Ok(());
        }
        if l.room.is_some_and(|n| l.rows.len() >= n) {
            return Err(PackError::Refused { code: "hidden_limit".into(), message: "Full.".into() });
        }
        l.rows.push(h.clone());
        Ok(())
    }
    fn unhide(&self, _: &str, id: &str) -> Result<(), PackError> {
        self.up()?.rows.retain(|r| r.author_id != id);
        Ok(())
    }
}

/// A round of `c` with `api`, as `account`; `between` runs after the
/// server answered and before it's written here.
fn round_with(c: &Connection, api: &Fake, account: &str, between: impl FnOnce()) -> Result<(), PackError> {
    sync(api, "token", || to_send(c, account).map_err(|_| PackError::Offline), |r| {
        between();
        merge(c, account, r).map_err(|_| PackError::Offline)
    })
}

fn round(c: &Connection, api: &Fake) {
    round_with(c, api, "one", || ()).unwrap();
}

#[test]
fn hiding_and_unhiding_are_kept_and_twice_is_once() {
    let c = library();
    assert!(hidden(&c).is_empty());
    hide(&c, ANA, "Ana", 100).unwrap();
    hide(&c, BEN, "Ben\u{7}", 200).unwrap();
    hide(&c, ANA, "Someone else", 300).unwrap();
    assert_eq!(names(&c), ["Ben", "Ana"], "the newest first, under the name they had then");
    assert_eq!(since(&hidden(&c)[0]), "1 January 1970");
    unhide(&c, ANA, 250).unwrap();
    unhide(&c, ANA, 250).unwrap();
    assert_eq!(names(&c), ["Ben"]);
    for bad in ["", "ana", "au_", "pk_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
        assert!(hide(&c, bad, "x", 1).is_err(), "{bad}");
    }
    // Whatever is in the row, it's read as a list.
    learning_skills_store::write_meta_in(&c, "packs.hidden_authors", "{\"authors\":[7,{\"id\":\"x\"}],\"gone\":3}").unwrap();
    assert!(hidden(&c).is_empty());
}

#[test]
fn two_devices_of_an_account_come_to_the_same_list() {
    let (mac, phone, api) = (library(), library(), Fake::default());
    hide(&mac, ANA, "Ana", 100).unwrap();
    hide(&phone, BEN, "Ben", 200).unwrap();
    round(&mac, &api);
    round(&phone, &api);
    assert_eq!(names(&phone), ["Ben", "Ana"]);
    round(&mac, &api);
    assert_eq!(names(&mac), ["Ben", "Ana"]);

    // Unhidden on one, it goes on the other, and isn't sent back.
    unhide(&phone, ANA, 250).unwrap();
    round(&phone, &api);
    round(&mac, &api);
    assert_eq!((names(&mac), names(&phone), api.names()), (vec!["Ben".into()], vec!["Ben".into()], vec!["Ben".to_string()]));
    // Hidden again after that.
    hide(&phone, ANA, "Ana", 300).unwrap();
    round(&phone, &api);
    round(&mac, &api);
    assert_eq!(names(&mac), ["Ana", "Ben"]);
}

#[test]
fn offline_nothing_changes_and_it_goes_the_next_time() {
    let (c, api) = (library(), Fake::default());
    hide(&c, ANA, "Ana", 100).unwrap();
    round(&c, &api);
    api.0.lock().unwrap().down = true;
    unhide(&c, ANA, 250).unwrap();
    hide(&c, BEN, "Ben", 200).unwrap();
    assert_eq!(round_with(&c, &api, "one", || ()), Err(PackError::Offline));
    assert_eq!(names(&c), ["Ben"]);
    api.0.lock().unwrap().down = false;
    round(&c, &api);
    assert_eq!((names(&c), api.names()), (vec!["Ben".into()], vec!["Ben".to_string()]));
}

/// A long list goes over in parts: what the server took isn't sent again.
#[test]
fn a_round_the_server_cuts_off_goes_on_from_there() {
    let (c, api) = (library(), Fake::default());
    for i in 0..5 {
        hide(&c, &format!("au_{i:032x}"), &format!("Author {i}"), i).unwrap();
    }
    for there in [2, 4] {
        api.0.lock().unwrap().calls = Some(2);
        assert_eq!(round_with(&c, &api, "one", || ()), Err(PackError::RetryLater));
        assert_eq!((names(&c).len(), api.names().len()), (5, there));
    }
    api.0.lock().unwrap().calls = Some(1);
    round(&c, &api);
    assert_eq!((names(&c).len(), api.names().len()), (5, 5));
}

/// What's done while the server is being asked stands, and is sent the
/// next time.
#[test]
fn a_change_made_during_a_round_is_kept() {
    let (c, api) = (library(), Fake::default());
    hide(&c, ANA, "Ana", 100).unwrap();
    hide(&c, BEN, "Ben", 200).unwrap();
    round_with(&c, &api, "one", || {
        unhide(&c, ANA, 250).unwrap();
        hide(&c, CAT, "Cat", 300).unwrap();
    })
    .unwrap();
    assert_eq!(names(&c), ["Cat", "Ben"]);
    round(&c, &api);
    assert_eq!(names(&c), ["Cat", "Ben"]);
    let mut there = api.names();
    there.sort();
    assert_eq!(there, ["Ben", "Cat"]);
}

/// A full account: the ones it wouldn't take stay hidden here.
#[test]
fn authors_the_account_has_no_room_for_stay_hidden_here() {
    let (c, api) = (library(), Fake::default());
    api.0.lock().unwrap().room = Some(1);
    hide(&c, ANA, "Ana", 100).unwrap();
    hide(&c, BEN, "Ben", 200).unwrap();
    for _ in 0..2 {
        round(&c, &api);
        assert_eq!(names(&c), ["Ben", "Ana"]);
    }
    assert_eq!(api.names().len(), 1);
}

/// Another account signs in on this device: nobody hidden here comes back.
#[test]
fn another_account_gets_the_devices_list_and_loses_none_of_its_own() {
    let (c, one, two) = (library(), Fake::default(), Fake::default());
    hide(&c, ANA, "Ana", 100).unwrap();
    hide(&c, BEN, "Ben", 200).unwrap();
    round(&c, &one);
    unhide(&c, BEN, 250).unwrap();
    two.0.lock().unwrap().rows = vec![Hidden { author_id: BEN.into(), name: "Ben".into(), at: 50 }];
    round_with(&c, &two, "two", || ()).unwrap();
    assert_eq!(names(&c), ["Ana", "Ben"], "Ben was unhidden for the first account");
    assert_eq!(two.names().len(), 2);
}

/// Unhidden just after the other account signed in, before a round with it
/// worked: that stands too.
#[test]
fn an_unhide_after_switching_accounts_isnt_lost() {
    let (c, one, two) = (library(), Fake::default(), Fake::default());
    hide(&c, BEN, "Ben", 100).unwrap();
    round(&c, &one);
    two.0.lock().unwrap().rows = vec![Hidden { author_id: BEN.into(), name: "Ben".into(), at: 50 }];
    two.0.lock().unwrap().down = true;
    round_with(&c, &two, "two", || ()).unwrap_err();
    unhide(&c, BEN, 250).unwrap();
    two.0.lock().unwrap().down = false;
    round_with(&c, &two, "two", || ()).unwrap();
    assert!(names(&c).is_empty() && two.names().is_empty());
}

/// Unhidden here long ago and not sent, then hidden on another device: the
/// later of the two counts.
#[test]
fn an_old_unhide_doesnt_undo_a_newer_hide() {
    let (c, api) = (library(), Fake::default());
    hide(&c, ANA, "Ana", 100).unwrap();
    unhide(&c, ANA, 250).unwrap();
    api.0.lock().unwrap().rows = vec![Hidden { author_id: ANA.into(), name: "Ana".into(), at: 900 }];
    round(&c, &api);
    assert_eq!((names(&c), api.names()), (vec!["Ana".into()], vec!["Ana".to_string()]));
}

/// Hidden and unhidden again while an older unhide is on its way: the new
/// one is still sent.
#[test]
fn an_unhide_again_during_a_round_is_kept() {
    let (c, api) = (library(), Fake::default());
    hide(&c, ANA, "Ana", 100).unwrap();
    unhide(&c, ANA, 250).unwrap();
    api.0.lock().unwrap().rows = vec![Hidden { author_id: ANA.into(), name: "Ana".into(), at: 900 }];
    round_with(&c, &api, "one", || {
        hide(&c, ANA, "Ana", 950).unwrap();
        unhide(&c, ANA, 951).unwrap();
    })
    .unwrap();
    assert!(names(&c).is_empty());
    round(&c, &api);
    assert!(names(&c).is_empty() && api.names().is_empty());
}

struct Tokens(Mutex<Option<String>>);

impl TokenStore for Tokens {
    fn get(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, v: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(v.into());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[test]
fn the_engine_syncs_only_when_signed_in_to_that_server() {
    let d = std::env::temp_dir().join(format!("lsa-engine-hidden-{}-{}", std::process::id(), learning_skills_store::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    let e = Engine::open(d.join("library.db").to_string_lossy().into_owned(), "Test phone".into()).unwrap();
    let api = Fake::default();
    let server = PackServer::with_api(SERVER.into(), Box::new(api.clone()));
    e.pack_hide(ANA.into(), "Ana".into()).unwrap();

    let tokens = Tokens(Mutex::new(None));
    e.pack_hidden_sync(&server, &tokens).unwrap();
    let signed = |server: &str| serde_json::json!({ "v": 1, "server": server, "user_id": "u1", "library_id": "l1", "token": "t" }).to_string();
    tokens.set(&signed("https://other.example.org")).unwrap();
    e.pack_hidden_sync(&server, &tokens).unwrap();
    assert!(api.names().is_empty(), "nothing is sent for another server's account");

    tokens.set(&signed(SERVER)).unwrap();
    e.pack_hidden_sync(&server, &tokens).unwrap();
    assert_eq!(api.names(), ["Ana"]);
    e.pack_unhide(ANA.into()).unwrap();
    assert!(e.pack_hidden().unwrap().is_empty());
    api.0.lock().unwrap().down = true;
    assert_eq!(e.pack_hidden_sync(&server, &tokens), Err(PackServerError::Offline));
    api.0.lock().unwrap().down = false;
    e.pack_hidden_sync(&server, &tokens).unwrap();
    assert!(api.names().is_empty());
    drop(e);
    let _ = std::fs::remove_dir_all(&d);
}
