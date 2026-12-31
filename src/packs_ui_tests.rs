//! Signing in from the account chip, in a whole `Workspace` on a
//! temporary library, against a fake server and a store in memory: never
//! the network or the Keychain.

use super::Backend;
use crate::account_client::{AccountState, MemoryTokens};
use crate::app::Workspace;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_engine::account::TokenStore;
use learning_skills_net::account::{AccountApi, DeviceInfo, SignedIn, Verify};
use learning_skills_sync::TransportError;
use std::sync::{Arc, Mutex};

const TOKEN: &str = "secret-token-made-for-this-test";

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    offline: Mutex<bool>,
}

impl Fake {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn log(&self, s: String) -> Result<(), TransportError> {
        self.calls.lock().unwrap().push(s);
        if *self.offline.lock().unwrap() { Err(TransportError::Offline) } else { Ok(()) }
    }
}

impl AccountApi for Fake {
    fn start(&self, email: &str) -> Result<(), TransportError> {
        self.log(format!("start {email}"))
    }
    fn verify(&self, v: &Verify) -> Result<SignedIn, TransportError> {
        self.log(format!("verify {} {}", v.email, v.code))?;
        if v.code != "12345678" {
            return Err(TransportError::Unauthorized);
        }
        Ok(SignedIn { device_token: TOKEN.into(), user_id: "u".into(), library_id: "l".into(), server_id: "s".into() })
    }
    fn devices(&self, _: &str) -> Result<Vec<DeviceInfo>, TransportError> {
        Ok(vec![])
    }
    fn remove_device(&self, token: &str, _: &str) -> Result<(), TransportError> {
        self.log(format!("remove {token}"))
    }
}

/// A workspace whose sign-in goes to `fake` (`server`: none is "not
/// online"), signed out.
fn open<'a>(cx: &'a mut TestAppContext, server: Option<&str>) -> (Entity<Workspace>, Arc<Fake>, Arc<MemoryTokens>, &'a mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    let (fake, tokens) = (Arc::new(Fake::default()), Arc::new(MemoryTokens::default()));
    let (f, t, server) = (fake.clone(), tokens.clone(), server.map(str::to_string));
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        cx.set_global(super::FindPacksOn);
        cx.set_global(Backend { server, api: f, tokens: t, packs: Arc::new(learning_skills_net::packs::HttpPacks::new("https://packs.invalid")) });
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    ws.update(cx, |ws, cx| {
        ws.sidebar_open = true;
        ws.sidebar_tab = crate::sidebar::SidebarTab::Notes;
        cx.notify();
    });
    cx.run_until_parked();
    (ws, fake, tokens, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn state(cx: &mut VisualTestContext) -> AccountState {
    cx.update(|_, cx| super::account(cx))
}

fn error(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    ws.read_with(cx, |ws, _| ws.packs.sign_in.as_ref().and_then(|s| s.error.clone()))
}

#[gpui::test]
fn with_no_server_sign_in_waits_and_the_chip_says_local(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-not-online");
    let (ws, fake, _, cx) = open(cx, None);
    assert_eq!(state(cx), AccountState::NotOnline);
    click(cx, "account-chip");
    click(cx, "account-menu-sign-in");
    assert!(cx.debug_bounds("account-menu").is_some(), "a disabled item: the menu stays");
    assert!(cx.debug_bounds("sign-in-card").is_none());
    assert!(ws.read_with(cx, |ws, _| ws.packs.sign_in.is_none()));
    assert!(fake.calls().is_empty());
}

#[gpui::test]
fn an_email_code_signs_in_and_sign_out_forgets_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-sign-in");
    let (ws, fake, tokens, cx) = open(cx, Some("https://api.example.test"));
    assert_eq!(state(cx), AccountState::SignedOut);

    click(cx, "account-chip");
    click(cx, "account-menu-sign-in");
    assert!(cx.debug_bounds("sign-in-card").is_some(), "the sheet opens");
    let (soon, field) = (cx.debug_bounds("sign-in-soon").expect("that new accounts open soon"), cx.debug_bounds("sign-in-field").unwrap());
    assert!(soon.bottom() <= field.top(), "before the email field");
    assert!(cx.debug_bounds("account-menu").is_none(), "the menu closed");

    // What making an account agrees to, a click away.
    click(cx, "sign-in-terms");
    assert_eq!(cx.opened_url().as_deref(), Some(super::TERMS_URL));
    assert!(cx.debug_bounds("sign-in-card").is_some(), "the sheet stays");
    click(cx, "sign-in-field");

    // Not an address: said here, nothing sent.
    cx.simulate_input("sam");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(error(&ws, cx).is_some_and(|e| e.contains("email address")));
    assert!(fake.calls().is_empty());

    cx.simulate_input("@example.org");
    click(cx, "sign-in-next");
    assert_eq!(fake.calls(), ["start sam@example.org"]);
    assert!(cx.debug_bounds("sign-in-resend").is_some(), "the code step");

    // A wrong code says so and stays.
    cx.simulate_input("87654321");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(error(&ws, cx).is_some_and(|e| e.contains("isn't right")), "{:?}", error(&ws, cx));
    assert_eq!(state(cx), AccountState::SignedOut);
    assert_eq!(tokens.get(), None);

    // Typing clears the error; the right code signs in and closes.
    cx.simulate_keystrokes("cmd-a backspace");
    cx.simulate_input("1234 5678");
    click(cx, "sign-in-next");
    assert_eq!(state(cx), AccountState::SignedIn { email: "sam@example.org".into() });
    assert!(cx.debug_bounds("sign-in-card").is_none(), "the sheet closed");
    assert!(tokens.get().unwrap().contains(TOKEN), "the token is in the store");

    // The menu names the account and offers Sign out; the window's text
    // never holds the token.
    click(cx, "account-chip");
    assert!(cx.debug_bounds("account-menu-sign-in").is_none());
    click(cx, "account-menu-sign-out");
    assert_eq!(state(cx), AccountState::SignedOut);
    assert_eq!(fake.calls().last().unwrap(), &format!("remove {TOKEN}"));
    assert_eq!(tokens.get(), None);
}

#[gpui::test]
fn offline_the_sheet_says_your_notes_are_fine_and_escape_closes_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-sign-in-offline");
    let (ws, fake, _, cx) = open(cx, Some("https://api.example.test"));
    *fake.offline.lock().unwrap() = true;
    click(cx, "account-chip");
    click(cx, "account-menu-sign-in");
    cx.simulate_input("sam@example.org");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(error(&ws, cx).as_deref(), Some("Can't reach the server. Your notes are fine; try again when you're online."));
    assert!(cx.debug_bounds("sign-in-error").is_some(), "shown on the sheet");
    assert!(cx.debug_bounds("sign-in-resend").is_none(), "still the email step");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("sign-in-card").is_none());
}

/// The terms are on the website, while its folder is here to compare.
#[test]
fn the_terms_are_on_the_website() {
    if let Ok(site) = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("site/site.json")) {
        let site: serde_json::Value = serde_json::from_str(&site).unwrap();
        assert_eq!(super::TERMS_URL, format!("{}/terms.html", site["site_url"].as_str().unwrap()));
    }
}

/// The first-launch page's icon is the app's own file (`assets/`), so the
/// app builds without the website's folder, and it's the app icon's small
/// drawing (`scripts/site/icons.py` makes it). The website's own can be
/// another one for a while; `scripts/site/test_site.py` checks that.
#[test]
fn the_apps_icon_is_its_own_copy_and_the_icons_drawing() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/packs_ui.rs")).unwrap();
    assert!(!source.contains(concat!("\"../", "site/")), "packs_ui.rs embeds a file from site/");
    for (name, drawing) in [("icon.svg", "snail-small.svg"), ("icon-dark.svg", "snail-small-dark.svg")] {
        let ours = std::fs::read_to_string(root.join("assets").join(name)).unwrap_or_else(|e| panic!("assets/{name}: {e}"));
        let drawn = std::fs::read_to_string(root.join("design/icon/svg").join(drawing)).unwrap();
        let drawn = drawn
            .replacen(r#"width="1024" height="1024" viewBox"#, r#"width="64" height="64" viewBox"#, 1)
            .replacen(r#"<rect width="1024" height="1024""#, r#"<rect width="1024" height="1024" rx="224""#, 1);
        assert!(ours == drawn, "assets/{name} isn't the icon's drawing: run scripts/site/icons.py");
    }
}

/// Opened from Settings, the sheet gives the keys back to Settings however
/// it closes, never to the note behind: what's typed next can't land there.
#[gpui::test]
fn closed_over_settings_the_keys_go_to_settings_not_the_note(cx: &mut TestAppContext) {
    use crate::settings_overlay::{Section, open_settings};
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-sign-in-settings");
    let (ws, _, _, cx) = open(cx, Some("https://api.example.test"));
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    let note = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc));
    let before = note(cx);
    for way in ["escape", "cancel", "outside", "signed in"] {
        ws.update_in(cx, |ws, window, cx| open_settings(ws, Some(Section::Account), window, cx));
        cx.run_until_parked();
        click(cx, "account-email");
        cx.simulate_keystrokes("cmd-a backspace");
        cx.simulate_input("sam@example.org");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sign-in-card").is_some(), "{way}: the sheet is open");
        match way {
            "escape" => cx.simulate_keystrokes("escape"),
            "cancel" => click(cx, "sign-in-cancel"),
            "outside" => cx.simulate_click(gpui::point(gpui::px(1190.), gpui::px(600.)), gpui::Modifiers::none()),
            _ => {
                cx.simulate_input("12345678");
                cx.simulate_keystrokes("enter");
            }
        }
        cx.run_until_parked();
        assert!(cx.debug_bounds("sign-in-card").is_none(), "{way}: the sheet closed");
        cx.simulate_input("oops");
        cx.run_until_parked();
        assert_eq!(note(cx), before, "{way}: typed into the note behind Settings");
        let inside = ws.update_in(cx, |ws, window, cx| (ws.settings.open, ws.settings.focus.contains_focused(window, cx)));
        assert_eq!(inside, (true, true), "{way}: Settings is open and has the keys");
    }
    assert_eq!(state(cx), AccountState::SignedIn { email: "sam@example.org".into() });
    // And they work there: Esc closes Settings, and the note has them again.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!ws.read_with(cx, |ws, _| ws.settings.open));
    cx.simulate_input("mine");
    cx.run_until_parked();
    assert_ne!(note(cx), before, "typed into the note once Settings is closed");
}

/// Signed out, Tab reaches the page's email field, and leaves it.
#[gpui::test]
fn tab_reaches_the_account_pages_email_field(cx: &mut TestAppContext) {
    use crate::settings_overlay::{Section, open_settings};
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-email-tab");
    let (ws, fake, _, cx) = open(cx, Some("https://api.example.test"));
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    ws.update_in(cx, |ws, window, cx| open_settings(ws, Some(Section::Account), window, cx));
    cx.run_until_parked();
    let on_email = |cx: &mut VisualTestContext| ws.update_in(cx, |ws, window, cx| ws.account_page.email_has_keys(window, cx));
    let reached = (0..12).any(|_| {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        on_email(cx)
    });
    assert!(reached, "Tab reaches the email field");
    cx.simulate_input("sam@example.org");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(!on_email(cx), "and goes on to Continue");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(fake.calls(), ["start sam@example.org"]);
}

/// One rule for everything that opens over Settings (`refocus_editor`):
/// closed by Esc or a click beside it, that click is its own, Settings
/// stays, and it has the keys.
#[gpui::test]
fn whatever_closes_over_settings_the_keys_go_to_settings(cx: &mut TestAppContext) {
    use crate::settings_overlay::{Section, open_settings};
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-over-settings");
    // No server, so Find Packs asks nobody.
    let (ws, _, _, cx) = open(cx, None);
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    let note = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc));
    let over = |cx: &mut VisualTestContext| ws.update(cx, |ws, cx| ws.over_the_note(cx).is_some_and(|f| f != ws.settings.focus));
    // The tab list opens only with two tabs.
    ws.update_in(cx, |ws, window, cx| {
        let open = ws.current;
        let other = ws.lib(cx).roots().iter().copied().find(|&d| Some(d) != open).unwrap();
        ws.open_in_new_tab(other, true, window, cx);
    });
    cx.run_until_parked();
    let before = note(cx);
    for what in ["find packs", "a held pack", "deleted notes", "move to", "the tab list", "the search"] {
        for way in ["escape", "outside"] {
            ws.update_in(cx, |ws, window, cx| open_settings(ws, Some(Section::Shortcuts), window, cx));
            cx.run_until_parked();
            ws.update_in(cx, |ws, window, cx| match what {
                "find packs" => ws.open_find_packs(window, cx),
                "a held pack" => ws.open_held("SYNC TEST pack".into(), "1 note".into(), false, false, window, cx),
                "deleted notes" => assert!(ws.open_trash_panel(window, cx)),
                "move to" => {
                    let id = ws.current.unwrap();
                    ws.open_move(id, crate::sidebar::Slot::Tree, window, cx)
                }
                "the search" => ws.open_search(window, cx),
                _ => ws.open_tab_picker(window, cx),
            });
            cx.run_until_parked();
            assert!(over(cx), "{what}: open over Settings");
            if way == "escape" {
                cx.simulate_keystrokes("escape");
            } else {
                cx.simulate_click(gpui::point(gpui::px(1190.), gpui::px(600.)), gpui::Modifiers::none());
            }
            cx.run_until_parked();
            assert!(!over(cx), "{what}, {way}: closed");
            let inside = ws.update_in(cx, |ws, window, cx| (ws.settings.open, ws.settings.focus.contains_focused(window, cx)));
            assert_eq!(inside, (true, true), "{what}, {way}: Settings is open and has the keys");
            cx.simulate_input("oops");
            cx.run_until_parked();
            assert!(note(cx) == before, "{what}, {way}: typed into the note behind Settings");
        }
    }
}

/// ⌘, while the search is open: Settings is in front and has the keys;
/// closed by Esc, the search has them again, not the note behind it. A
/// result opened from the search over Settings is seen.
#[gpui::test]
fn settings_closed_over_the_search_gives_it_the_keys(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-search-settings");
    let (ws, _, _, cx) = open(cx, None);
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    let note = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc));
    let query = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.search.query(cx));
    let before = note(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_search(window, cx));
    cx.run_until_parked();
    cx.simulate_input("bre");
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    assert!(ws.update_in(cx, |ws, window, cx| ws.settings.open && ws.settings.focus.contains_focused(window, cx)), "Settings is in front");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| !ws.settings.open && ws.search.open));
    cx.simulate_input("ad");
    cx.run_until_parked();
    assert_eq!(query(cx), "bread");
    assert!(note(cx) == before, "typed into the note behind the search");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    // Over Settings, a result opens the note, Settings out of its way.
    ws.update_in(cx, |ws, window, cx| ws.show_settings(None, window, cx));
    ws.update_in(cx, |ws, window, cx| ws.open_search(window, cx));
    cx.run_until_parked();
    let title = ws.read_with(cx, |ws, cx| ws.lib(cx).get(ws.current.unwrap()).unwrap().title.text.clone());
    cx.simulate_input(&title);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| !ws.settings.open && !ws.search.open));
}

/// Opened behind a sign-in, a card leaves it the keys.
#[gpui::test]
fn a_card_opened_behind_a_sign_in_leaves_it_the_keys(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-behind-sign-in");
    let (ws, _, _, cx) = open(cx, Some("https://api.example.test"));
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    ws.update_in(cx, |ws, window, cx| {
        let open = ws.current;
        let other = ws.lib(cx).roots().iter().copied().find(|&d| Some(d) != open).unwrap();
        ws.open_in_new_tab(other, true, window, cx);
        ws.open_sign_in(window, cx);
    });
    cx.run_until_parked();
    let typed = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.packs.sign_in.as_ref().unwrap().field.read(cx).text().to_string());
    let mut all = String::new();
    for (what, letter) in ["find packs", "deleted notes", "move to", "the tab list", "the search"].into_iter().zip(["a", "b", "c", "d", "e"]) {
        ws.update_in(cx, |ws, window, cx| match what {
            "find packs" => ws.open_find_packs(window, cx),
            "deleted notes" => assert!(ws.open_trash_panel(window, cx)),
            "move to" => {
                let id = ws.current.unwrap();
                ws.open_move(id, crate::sidebar::Slot::Tree, window, cx)
            }
            "the search" => ws.open_search(window, cx),
            _ => ws.open_tab_picker(window, cx),
        });
        cx.run_until_parked();
        cx.simulate_input(letter);
        all.push_str(letter);
        assert_eq!(typed(cx), all, "{what}");
    }
}

/// ⌘, while a sheet is open: Settings opens under it, and the sheet keeps
/// the keys; Settings closed under it leaves them there too.
#[gpui::test]
fn settings_opened_under_a_sheet_leaves_it_the_keys(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-settings-under");
    let (ws, _, _, cx) = open(cx, Some("https://api.example.test"));
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    let note = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc));
    let typed = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.packs.sign_in.as_ref().unwrap().field.read(cx).text().to_string());
    let before = note(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_sign_in(window, cx));
    cx.run_until_parked();
    cx.simulate_input("sam");
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.settings.open));
    cx.simulate_input("uel");
    assert_eq!(typed(cx), "samuel");
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::close_settings(ws, window, cx));
    cx.run_until_parked();
    cx.simulate_input("@example.org");
    assert_eq!(typed(cx), "samuel@example.org", "Settings closed under the sheet");
    // Esc: the sheet first, then Settings, then the note.
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.packs.sign_in.is_none() && ws.settings.open));
    cx.simulate_input("oops");
    cx.run_until_parked();
    assert!(note(cx) == before, "typed into the note behind Settings");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!ws.read_with(cx, |ws, _| ws.settings.open));
    cx.simulate_input("mine");
    cx.run_until_parked();
    assert!(note(cx) != before, "the note has the keys once both are closed");
}

/// ⌘, in a sheet with several fields: the one being typed in keeps the keys.
#[gpui::test]
fn settings_opened_under_a_sheet_leaves_its_field_the_keys(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-settings-under-field");
    let (ws, _, _, cx) = open(cx, None);
    ws.update_in(cx, |ws, window, cx| ws.open_report("p".into(), "SYNC TEST pack", "Ana", window, cx));
    cx.run_until_parked();
    let (_, email) = ws.read_with(cx, |ws, _| ws.packs.report.as_ref().unwrap().fields());
    cx.update(|window, cx| window.focus(&gpui::Focusable::focus_handle(&email, cx), cx));
    cx.run_until_parked();
    cx.simulate_input("sam");
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.settings.open));
    cx.simulate_input("uel");
    assert_eq!(email.read_with(cx, |f, _| f.text().to_string()), "samuel");
}
