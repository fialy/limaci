//! The first launch: the welcome screen (`welcome_screen`), once, for a
//! brand-new library; and the sign-in page its link opens. Opening the
//! example, Skip or signing in ends it for good. In a whole `Workspace` on a temporary library, against a fake
//! server: never the network or the Keychain.

use crate::account_client::{AccountState, MemoryTokens};
use crate::app::Workspace;
use crate::packs_ui::{Backend, FIRST_RUN_KEY};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_engine::account::TokenStore;
use learning_skills_net::account::{AccountApi, DeviceInfo, SignedIn, Verify};
use learning_skills_sync::TransportError;
use std::sync::{Arc, Mutex};

const SERVER: &str = "https://api.example.test";
const CODE: &str = "12345678";

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
}

impl AccountApi for Fake {
    fn start(&self, email: &str) -> Result<(), TransportError> {
        self.calls.lock().unwrap().push(format!("start {email}"));
        Ok(())
    }
    fn verify(&self, v: &Verify) -> Result<SignedIn, TransportError> {
        self.calls.lock().unwrap().push(format!("verify {}", v.email));
        if v.code != CODE {
            return Err(TransportError::Unauthorized);
        }
        Ok(SignedIn { device_token: "tok-first".into(), user_id: "u".into(), library_id: "l".into(), server_id: "s".into() })
    }
    fn devices(&self, _: &str) -> Result<Vec<DeviceInfo>, TransportError> {
        Ok(vec![])
    }
    fn remove_device(&self, _: &str, _: &str) -> Result<(), TransportError> {
        Ok(())
    }
}

/// How the app is launched for the test.
struct Launch {
    online: bool,
    /// The real launch asks; other windows and tests don't.
    at_launch: bool,
}

/// The app's first window on the library in the current `TestDir`.
fn launch<'a>(cx: &'a mut TestAppContext, l: Launch) -> (Entity<Workspace>, Arc<Fake>, Arc<MemoryTokens>, &'a mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    let fake = Arc::new(Fake::default());
    let tokens = Arc::new(MemoryTokens::default());
    let (f, t) = (fake.clone(), tokens.clone());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        let packs = Arc::new(learning_skills_net::packs::HttpPacks::new("https://packs.invalid"));
        cx.set_global(Backend { server: l.online.then(|| SERVER.to_string()), api: f, tokens: t, packs });
        if l.at_launch {
            crate::packs_ui::ask_at_launch(cx);
        }
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, fake, tokens, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// `launch` on a brand-new library, then its sign-in page: by the welcome
/// screen's link, or without a server (it has no link then) straight away.
fn launch_page(cx: &mut TestAppContext, online: bool) -> (Entity<Workspace>, Arc<Fake>, Arc<MemoryTokens>, &mut VisualTestContext) {
    let (ws, fake, tokens, cx) = launch(cx, Launch { online, at_launch: true });
    assert!(welcome_shown(cx) && !page_shown(cx), "the welcome screen comes first");
    if online {
        click(cx, "welcome-sign-in");
    } else {
        ws.update_in(cx, |ws, window, cx| {
            ws.packs.welcome = None;
            ws.start_sign_in(true, window, cx)
        });
        cx.run_until_parked();
    }
    assert!(page_shown(cx) && !welcome_shown(cx));
    (ws, fake, tokens, cx)
}

fn welcome_shown(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("welcome-screen").is_some()
}

fn page_shown(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("first-run").is_some()
}

fn mark() -> Option<String> {
    crate::persistence::read_meta(FIRST_RUN_KEY)
}

#[gpui::test]
fn a_new_library_asks_once_and_skip_ends_it_for_good(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-skip");
    let (ws, fake, _, cx) = launch_page(cx, true);
    assert!(page_shown(cx), "a brand-new library asks");
    assert!(cx.debug_bounds("first-run-skip").is_some(), "Skip is always there");
    assert_eq!(mark().as_deref(), Some("ask"));
    click(cx, "first-run-skip");
    assert!(!page_shown(cx));
    assert_eq!(mark().as_deref(), Some("done"));
    assert!(fake.calls.lock().unwrap().is_empty(), "nothing sent");
    assert_eq!(ws.read_with(cx, |_, cx| crate::packs_ui::account(cx)), AccountState::SignedOut);
    // The notes are there, as after any first launch.
    assert!(ws.read_with(cx, |ws, cx| !ws.lib(cx).roots().is_empty()));
}

#[gpui::test]
fn after_skip_the_next_launch_doesnt_ask(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-again");
    // The library was seeded, then skipped, on an earlier launch.
    crate::persistence::open_library().unwrap();
    crate::persistence::write_meta(FIRST_RUN_KEY, "done");
    let (_ws, _, _, cx) = launch(cx, Launch { online: true, at_launch: true });
    assert!(!welcome_shown(cx) && !page_shown(cx));
}

/// The very first start: the AI panel is open beside the example, the
/// welcome screen over all of it, and it's there when that ends. Closed,
/// it stays closed at the next start.
#[gpui::test]
fn a_new_library_starts_with_the_ai_panel_open_and_closing_it_is_remembered(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new_library("first-run-panel");
    let first = |cx: &mut TestAppContext| {
        let (ws, _, _, cx) = launch(cx, Launch { online: true, at_launch: true });
        let welcome = cx.debug_bounds("welcome-screen").expect("the welcome screen");
        assert_eq!(welcome, gpui::Bounds::new(Default::default(), cx.update(|w, _| w.viewport_size())), "over the whole window");
        click(cx, "welcome-open");
        for _ in 0..40 {
            cx.executor().advance_clock(std::time::Duration::from_millis(100));
            cx.update(|w, _| w.refresh());
            cx.run_until_parked();
        }
        assert!(!welcome_shown(cx));
        assert!(ws.read_with(cx, |ws, _| ws.agent_open) && cx.debug_bounds("agent-choose").is_some(), "there when it ends");
        let title = ws.read_with(cx, |ws, cx| ws.lib(cx).get(ws.current.unwrap()).unwrap().title.text.clone());
        assert_eq!(title, crate::welcome::skill().0, "beside the example");
        ws.update_in(cx, |ws, window, cx| ws.toggle_agent(window, cx));
        cx.executor().advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
    };
    first(cx);
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    assert!(!ws.read_with(cx, |ws, _| ws.agent_open), "closed is remembered");
}

/// A library with notes keeps the panel as it was: closed, open, or never
/// saved at all.
#[gpui::test]
fn a_library_from_before_keeps_its_ai_panel_as_it_was(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    for (saved, open) in [(None, false), (Some("0"), false), (Some("1"), true)] {
        let _dir = crate::persistence::TestDir::new_library("first-run-old-panel");
        let mut lib = learning_skills_core::Library::new();
        lib.create_note("SYNC TEST mine", None);
        crate::persistence::save_changes(&mut lib);
        if let Some(v) = saved {
            crate::persistence::write_meta(crate::session::AGENT_OPEN, v);
        }
        crate::persistence::open_library().unwrap();
        assert_eq!(crate::persistence::read_meta(crate::session::AGENT_OPEN).as_deref(), saved, "nothing written");
        let (ws, _, _, cx) = launch(cx, Launch { online: true, at_launch: true });
        assert_eq!(ws.read_with(cx, |ws, _| ws.agent_open), open, "{saved:?}");
    }
}

#[gpui::test]
fn a_library_opened_before_this_page_existed_isnt_asked(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-old");
    // An existing library: opened before, with no mark at all.
    crate::persistence::open_library().unwrap();
    crate::persistence::with_conn(|c| {
        c.execute("DELETE FROM meta WHERE key = ?", [FIRST_RUN_KEY]).unwrap();
    });
    let (_ws, _, _, cx) = launch(cx, Launch { online: true, at_launch: true });
    assert!(!welcome_shown(cx) && !page_shown(cx));
    assert_eq!(mark(), None, "and nothing is written");
}

#[gpui::test]
fn signing_in_on_the_page_keeps_the_token_and_ends_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-sign-in");
    let (ws, fake, tokens, cx) = launch_page(cx, true);
    assert!(page_shown(cx));
    cx.simulate_input("sam@example.org");
    click(cx, "sign-in-next");
    cx.simulate_input(CODE);
    click(cx, "sign-in-next");
    assert_eq!(fake.calls.lock().unwrap().as_slice(), ["start sam@example.org", "verify sam@example.org"]);
    assert!(!page_shown(cx));
    assert_eq!(mark().as_deref(), Some("done"));
    assert_eq!(ws.read_with(cx, |_, cx| crate::packs_ui::account(cx)), AccountState::SignedIn { email: "sam@example.org".into() });
    assert!(tokens.get().is_some_and(|s| s.contains("tok-first")));
}

#[gpui::test]
fn a_wrong_code_keeps_the_page_and_skip_still_works(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-wrong");
    let (_ws, _, tokens, cx) = launch_page(cx, true);
    cx.simulate_input("sam@example.org");
    click(cx, "sign-in-next");
    cx.simulate_input("00000000");
    click(cx, "sign-in-next");
    assert!(page_shown(cx));
    assert!(cx.debug_bounds("sign-in-error").is_some());
    assert_eq!(mark().as_deref(), Some("ask"), "not answered yet");
    click(cx, "first-run-skip");
    assert!(!page_shown(cx));
    assert!(tokens.get().is_none());
}

#[gpui::test]
fn not_online_offers_only_skip_and_sends_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-offline");
    let (ws, fake, _, cx) = launch_page(cx, false);
    assert!(page_shown(cx));
    assert!(cx.debug_bounds("first-run-not-online").is_some(), "says why");
    assert!(cx.debug_bounds("sign-in-field").is_none() && cx.debug_bounds("sign-in-next").is_none(), "no way to send anything");
    cx.simulate_input("sam@example.org");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // Even a valid email put straight into the field sends nothing.
    ws.update(cx, |ws, cx| {
        let field = ws.packs.sign_in.as_ref().unwrap().field.clone();
        field.update(cx, |f, cx| f.set_text("sam@example.org", cx));
        ws.sign_in_next(cx);
    });
    cx.run_until_parked();
    assert!(fake.calls.lock().unwrap().is_empty());
    click(cx, "first-run-skip");
    assert!(!page_shown(cx));
    assert_eq!(mark().as_deref(), Some("done"));
}

#[gpui::test]
fn only_the_launch_window_asks(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-windows");
    // Not at launch (tests, New Window): never asked, mark kept.
    let (_ws, _, _, cx) = launch(cx, Launch { online: true, at_launch: false });
    assert!(!welcome_shown(cx) && !page_shown(cx));
    assert_eq!(mark().as_deref(), Some("ask"));
}

/// Each of `selectors` is drawn inside `card`.
fn inside(cx: &mut VisualTestContext, card: &'static str, selectors: &[&'static str]) {
    let c = cx.debug_bounds(card).unwrap_or_else(|| panic!("{card} isn't drawn"));
    for s in selectors {
        let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} isn't drawn"));
        assert!(b.left() >= c.left() && b.right() <= c.right() && b.top() >= c.top() && b.bottom() <= c.bottom(), "{s} at {b:?} is outside {card} {c:?}");
    }
}

#[gpui::test]
fn the_page_has_the_icon_the_promise_the_card_and_the_footer(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-layout");
    let (_ws, _, _, cx) = launch_page(cx, true);
    for s in ["first-run-icon", "first-run-tagline", "first-run-card", "first-run-footer"] {
        assert!(cx.debug_bounds(s).is_some(), "{s} isn't drawn");
    }
    // Top to bottom: icon, tagline, card, footer.
    let y = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap().top();
    assert!(y(cx, "first-run-icon") < y(cx, "first-run-tagline"));
    assert!(y(cx, "first-run-tagline") < y(cx, "first-run-card"));
    assert!(y(cx, "first-run-card") < y(cx, "first-run-footer"));
    inside(cx, "first-run-card", &["sign-in-field", "first-run-skip", "sign-in-next"]);
    // Skip and Continue share the row, side by side.
    let (skip, next) = (cx.debug_bounds("first-run-skip").unwrap(), cx.debug_bounds("sign-in-next").unwrap());
    assert!(skip.right() <= next.left() && (skip.top() - next.top()).abs() < gpui::px(1.));

    // The code step keeps Skip, and its two links.
    cx.simulate_input("sam@example.org");
    click(cx, "sign-in-next");
    inside(cx, "first-run-card", &["sign-in-field", "sign-in-other-email", "sign-in-resend", "first-run-skip", "sign-in-next"]);
}

#[gpui::test]
fn not_online_the_card_says_so_with_skip_inside(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-layout-offline");
    let (_ws, _, _, cx) = launch_page(cx, false);
    inside(cx, "first-run-card", &["first-run-not-online", "first-run-skip"]);
    assert!(cx.debug_bounds("first-run-footer").is_some());
}

#[gpui::test]
fn the_column_sits_in_the_middle_and_the_field_shows_its_focus(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("first-run-middle");
    let (_ws, _, _, cx) = launch_page(cx, true);
    let page = cx.debug_bounds("first-run").unwrap();
    let (icon, footer) = (cx.debug_bounds("first-run-icon").unwrap(), cx.debug_bounds("first-run-footer").unwrap());
    let (above, below) = (icon.top() - page.top(), page.bottom() - footer.bottom());
    // As much room above as below, give or take the bottom padding.
    assert!((above - below).abs() <= gpui::px(30.), "above {above:?}, below {below:?}");
    // The field has the focus at launch, and shows it.
    assert!(cx.debug_bounds("sign-in-field-focused").is_some(), "no focus ring");
}
