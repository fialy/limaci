//! Study sessions are gone from the app (the owner, 2026-12-31); what's stored
//! stays, and still syncs. An upgrade from a version that had them: a
//! library whose sidebar was on Study, or with a session still open, and
//! an iPhone that still has them. Temporary libraries, made-up names.

use crate::app::Workspace;
use crate::sidebar::SidebarTab;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_hub::testing::FakeTransport;
use learning_skills_store::{log, study as st};
use rusqlite::Connection;

fn guard(name: &str) -> impl Sized {
    let look = crate::design::theme_tests::hold_look();
    (crate::persistence::TestDir::new(&format!("study-gone-{name}")), look)
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    (ws, cx)
}

/// Every column of both tables, as stored.
fn stored(c: &Connection) -> Vec<String> {
    let mut all = Vec::new();
    for table in ["study_sessions", "study_items"] {
        let mut q = c.prepare(&format!("SELECT * FROM {table} ORDER BY rowid")).unwrap();
        let n = q.column_count();
        let rows = q.query_map([], |r| (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()).unwrap();
        all.extend(rows.map(|r| format!("{table}: {:?}", r.unwrap())));
    }
    all
}

/// The sidebar was on Study when the app was last open: it's on Notes.
#[gpui::test]
fn a_sidebar_left_on_study_opens_on_notes(cx: &mut TestAppContext) {
    let _g = guard("tab");
    crate::persistence::write_meta("sidebar.tab", "study");
    let (ws, cx) = open(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.sidebar_tab), SidebarTab::Notes);
    assert_eq!(SidebarTab::from_meta("study"), None);
    assert_eq!(SidebarTab::from_meta("chats"), Some(SidebarTab::Chats), "the others as before");
}

/// A session still running, paused, or left open for days: no clock, no
/// question, and it stays as it was stored, whatever is opened.
#[gpui::test]
fn a_session_left_open_shows_nothing_and_is_left_alone(cx: &mut TestAppContext) {
    let _g = guard("open");
    let now = crate::persistence::now();
    let c = crate::persistence::open().unwrap();
    let old = st::start_session_in(&c, "SYNC TEST days ago", now - 3 * 86_400).unwrap();
    st::add_study_item_in(&c, old, now - 3 * 86_400 + 60, "note", "gone", "Gone").unwrap();
    let paused = st::start_session_in(&c, "SYNC TEST paused", now - 1200).unwrap();
    st::pause_session_in(&c, paused, now - 900).unwrap();
    st::start_session_in(&c, "SYNC TEST running", now - 600).unwrap();
    let before = stored(&c);
    let (ws, cx) = open(cx);
    assert!(cx.debug_bounds("session-chip").is_none(), "a clock in the title bar");
    assert!(!cx.has_pending_prompt(), "a question");
    // Opening a note isn't recorded in it.
    ws.update_in(cx, |ws, window, cx| {
        let id = ws.shared.update(cx, |s, _| s.library.create_note("SYNC TEST opened", None)).unwrap();
        ws.open(id, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(stored(&c), before, "changed");
}

/// The only one open is days old: it isn't ended at the launch, as a
/// version with sessions did.
#[gpui::test]
fn a_session_left_open_for_days_isnt_ended(cx: &mut TestAppContext) {
    let _g = guard("days");
    let c = crate::persistence::open().unwrap();
    let start = crate::persistence::now() - 3 * 86_400;
    let old = st::start_session_in(&c, "SYNC TEST days ago", start).unwrap();
    st::add_study_item_in(&c, old, start + 60, "note", "gone", "Gone").unwrap();
    let before = stored(&c);
    let _ws = open(cx);
    assert_eq!(stored(&c), before, "changed");
}

/// An iPhone that still has sessions: one reaches this Mac's library whole
/// with a round, and so does its end; one stored here reaches the iPhone.
#[gpui::test]
fn a_session_from_an_iphone_still_syncs(cx: &mut TestAppContext) {
    let _g = guard("sync");
    let (ws, cx) = open(cx);
    // This Mac's own hub, as `phone` runs it, and an iPhone paired with it.
    let mac = crate::persistence::open().unwrap();
    log::enable_sync(&mac, Some("lib-study-gone")).unwrap();
    let storage = learning_skills_hub::SqliteStorage::open(&crate::persistence::db_path()).unwrap();
    let hub = std::sync::Arc::new(std::sync::Mutex::new(learning_skills_hub::Hub::new(Box::new(storage), "local", "lib-study-gone")));
    let to_hub = FakeTransport::new(hub.clone());
    let phone = learning_skills_store::open_in_memory().unwrap();
    learning_skills_store::write_meta_in(&phone, log::META_DEVICE_NAME, "iPhone").unwrap();
    log::enable_sync(&phone, Some("lib-study-gone")).unwrap();
    let own = st::start_session_in(&mac, "SYNC TEST made here", 500).unwrap();
    st::end_session_in(&mac, own, 600).unwrap();
    let id = st::start_session_in(&phone, "SYNC TEST session", 1000).unwrap();
    st::add_study_item_in(&phone, id, 1001, "note", "n-1", "A note").unwrap();
    let round = |cx: &mut VisualTestContext| {
        learning_skills_sync::sync_once(&phone, &to_hub).unwrap();
        let r = crate::phone::run_round(hub.clone()).unwrap();
        ws.update(cx, |ws, cx| _ = ws.after_phone_sync(r, cx));
        cx.run_until_parked();
        st::load_study_in(&mac)
    };
    let log = round(cx);
    assert_eq!((log.sessions.len(), log.sessions[0].name.as_str(), log.sessions[0].ended), (2, "SYNC TEST session", None));
    let s = log.sessions[0].id;
    assert_eq!(log.owners.get(&s).map(String::as_str), Some("iPhone"));
    assert_eq!(log.items[&s].iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), ["n-1"]);
    st::end_session_in(&phone, id, 2000).unwrap();
    assert_eq!(round(cx).sessions[0].ended, Some(2000));
    let there = st::load_study_in(&phone);
    assert_eq!(there.sessions.iter().find(|s| s.name == "SYNC TEST made here").and_then(|s| s.ended), Some(600), "this Mac's own went out");
    assert!(cx.debug_bounds("session-chip").is_none() && !cx.has_pending_prompt());
}
