//! What Settings › Account says when. (The whole way: `account_sync_tests`.)

use super::{Ask, Ended, Place, Shows, Way, at_time, before_the_move, last_used, shows};

#[test]
fn each_state_has_its_page() {
    use Ask::*;
    let at = |place, signed_in, ask, not_now| shows(place, signed_in, None, None, ask, not_now);
    assert_eq!(at(Place::Wifi, false, Nothing, false), Shows::SignIn);
    assert_eq!(at(Place::Wifi, true, Nothing, false), Shows::AskMove);
    assert_eq!(at(Place::Wifi, true, Nothing, true), Shows::OnWifi);
    assert_eq!(at(Place::Wifi, true, Move, true), Shows::AskMove);
    assert_eq!(at(Place::Account, true, Nothing, false), Shows::InAccount);
    assert_eq!(at(Place::Account, true, Back, false), Shows::AskBack);
    assert_eq!(at(Place::Account, true, Delete, false), Shows::Delete);
    // Signed out, no question that needs the account stays open.
    assert_eq!(at(Place::Account, false, Delete, false), Shows::SignedOut);
    // A move started before the app was closed.
    assert_eq!(at(Place::Moving, false, Nothing, false), Shows::Moving(Way::There));
    assert_eq!(at(Place::Returning, true, Nothing, false), Shows::Moving(Way::Back));
    // Stopped before anything was closed: said all the same.
    assert_eq!(shows(Place::Wifi, true, Some(Way::There), None, Nothing, false), Shows::Moving(Way::There));
    // One that went on by itself: how it ended, where that's still so.
    let ended = |place, signed_in, how| shows(place, signed_in, None, Some(how), Nothing, true);
    assert_eq!(ended(Place::Account, true, Ended::Done), Shows::Ended(Ended::Done));
    assert_eq!(ended(Place::Wifi, true, Ended::NeedsCode), Shows::Ended(Ended::NeedsCode));
    assert_eq!(ended(Place::Account, true, Ended::TooLate), Shows::Ended(Ended::TooLate));
    assert_eq!(ended(Place::Account, false, Ended::Done), Shows::SignedOut);
    assert_eq!(ended(Place::Wifi, false, Ended::NeedsCode), Shows::SignIn);
    assert_eq!(ended(Place::Wifi, true, Ended::Done), Shows::OnWifi);
}

#[test]
fn the_move_names_the_iphone_that_syncs_here() {
    let s = |names: &[&str]| before_the_move(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
    assert_eq!(s(&["Sam\u{2019}s iPhone"]), "This Mac syncs with Sam\u{2019}s iPhone over Wi-Fi. After the move, your devices sync through Limaci\u{2019}s server instead.");
    assert!(s(&[]).starts_with("After the move"));
    assert!(s(&["A", "B"]).contains("with A and B over"));
    assert!(s(&["A", "B", "C"]).contains("with 3 devices over"));
}

#[test]
fn a_device_was_last_used_on_a_day() {
    let now = crate::persistence::now();
    assert_eq!(last_used(now, now), "Last used today");
    assert_eq!(last_used(now + 90_000, now), "Last used today", "a clock ahead");
    assert_eq!(last_used(now - 5 * 86_400, now), "Last used 5 days ago");
    let t = at_time(now);
    assert!(t.len() == 5 && t.as_bytes()[2] == b':', "{t}");
}

/// Signed in, in an account that can't be reached: made-up data.
pub(crate) fn signed_in_for_test(ws: &gpui::Entity<crate::app::Workspace>, cx: &mut gpui::App) {
    use crate::account_client::{AccountState, MemoryTokens, Saved, keep};
    use learning_skills_net::account::{DeviceInfo, HttpAccount};
    let at = "http://127.0.0.1:1".to_string();
    let tokens = std::sync::Arc::new(MemoryTokens::default());
    keep(tokens.as_ref(), &Saved { server: at.clone(), email: "sam@example.org".into(), device_id: "mac".into(), token: "t".into(), user_id: "u".into(), library_id: "lib".into(), deleting: false }).unwrap();
    cx.set_global(crate::packs_ui::Backend {
        server: Some(at.clone()),
        api: std::sync::Arc::new(HttpAccount::new(&at)),
        tokens,
        packs: std::sync::Arc::new(learning_skills_net::packs::HttpPacks::new("https://packs.invalid")),
    });
    crate::packs_ui::set_account(AccountState::SignedIn { email: "sam@example.org".into() }, cx);
    let now = crate::persistence::now();
    let device = |id: &str, name: &str, days: i64, this| DeviceInfo { device_id: id.into(), name: name.into(), platform: "".into(), signed_in_at: now, last_seen: now - days * 86_400, this };
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let a = &mut s.account_sync;
            a.place = Place::Account;
            a.synced_at = Some(now);
            a.storage = Some((84_000_000, 500_000_000));
            a.devices = vec![device("mac", "Sam\u{2019}s Mac", 0, true), device("phone", "Sam\u{2019}s iPhone", 2, false)];
        });
        cx.notify();
    });
}

/// Every button of the page is reached by Tab and pressed by the keys, and
/// the storage has its bar.
#[gpui::test]
fn the_accounts_buttons_work_by_the_keys(cx: &mut gpui::TestAppContext) {
    use crate::settings_overlay::{Section, open_settings};
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("account-keys");
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| crate::app::Workspace::new_in(window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    cx.update(|_, cx| signed_in_for_test(&ws, cx));
    ws.update_in(cx, |ws, window, cx| open_settings(ws, Some(Section::Account), window, cx));
    cx.run_until_parked();
    let (whole, line) = (cx.debug_bounds("account-storage-bar").expect("the bar"), cx.debug_bounds("account-storage").unwrap());
    assert!(whole.size.height <= gpui::px(6.) && whole.size.width == line.size.width, "{whole:?} in {line:?}");
    let has = |cx: &mut gpui::VisualTestContext, id: &str| ws.update_in(cx, |ws, window, cx| ws.settings.stop(id, cx).is_focused(window));
    let mut reached = vec![];
    for _ in 0..12 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        for id in ["account-sign-out", "account-device-out-phone", "account-open-back", "account-open-delete"] {
            if has(cx, id) && !reached.contains(&id) {
                reached.push(id);
            }
        }
    }
    assert_eq!(reached.len(), 4, "{reached:?}");
    // Pressed, up to the question: nothing is deleted by it.
    ws.update_in(cx, |ws, window, cx| ws.settings.stop("account-open-delete", cx).focus(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-ask-delete").is_some());
    // Its code's field is a stop too, for the way back to it.
    let on_code = |cx: &mut gpui::VisualTestContext| ws.update_in(cx, |ws, window, cx| crate::design::text_field::has_keys(&ws.account_page.code, window, cx));
    assert!(on_code(cx), "it opens with the keys in the field");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(!on_code(cx));
    let back = (0..12).any(|_| {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        on_code(cx)
    });
    assert!(back, "Tab comes round to the code's field");
    // Not ready without its code, so no stop; Cancel is one.
    ws.update_in(cx, |ws, window, cx| ws.settings.stop("account-delete-cancel", cx).focus(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-ask-delete").is_none() && cx.debug_bounds("account-open-delete").is_some());
}
