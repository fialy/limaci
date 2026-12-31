//! The welcome screen: what it shows at a moment, when it shows at all,
//! and how it's left. On a temporary library, with a fake server.

use super::*;
use crate::app::Workspace;
use crate::sidebar;
use crate::packs_ui::{Backend, FIRST_RUN_KEY, ask_at_launch};
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;

// ---- the numbers ----

/// Its words read on the garden's sky, light and dark: wherever a line is
/// from the top down, in whatever window.
#[test]
fn its_colours_read_in_light_and_dark() {
    use crate::design::theme_tests::{contrast, hold_look};
    use crate::theme;
    let _look = hold_look();
    let was = theme::dark();
    let hex = |c: Hsla| {
        let c = Rgba::from(c);
        let b = |v: f32| (v * 255.).round() as u32;
        b(c.r) << 16 | b(c.g) << 8 | b(c.b)
    };
    let mut seen = vec![];
    for dark in [false, true] {
        theme::set_dark(dark);
        let sky = crate::snail_garden::sky(dark);
        for (what, fg, bg) in [
            ("the title at the top", look::title(), sky[0]),
            ("the title and the sign-in line", look::title(), sky[1]),
            ("the sentences at the top", look::sentence(), sky[0]),
            ("the sentences", look::sentence(), sky[1]),
            ("the button's words", look::on_button(), hex(look::button())),
        ] {
            let c = contrast(hex(fg), bg);
            assert!(c >= 4.5, "dark={dark}: {what} is {c:.2}");
        }
        seen.push([look::title(), look::sentence(), look::button(), look::on_button()].map(hex));
    }
    theme::set_dark(was);
    assert_eq!(seen, [[0x261628, 0x4e374e, 0x953ea3, 0xffffff], [0xffffff, 0xf5e4f8, 0xf1bcf7, 0x250c29]]);
}

#[test]
fn the_words_come_and_the_page_goes_without_a_jump() {
    assert_eq!((said(0.), said(0.2), said(0.9)), (0., 0., 1.));
    assert!(said(0.4) > 0. && said(0.4) < 1.);
    for n in 1..=240 {
        let (now, before) = (n as f64 / 240., (n - 1) as f64 / 240.);
        assert!((0. ..0.04).contains(&(said(now) - said(before))), "the words at {now}");
        assert!((0. ..0.02).contains(&(left_over(before) - left_over(now))), "leaving at {now}");
    }
    assert_eq!((left_over(0.), left_over(LEAVES)), (1., 0.));
}

#[test]
fn the_stage_fits_every_window() {
    assert_eq!(fit(1000., 660.), 1.);
    for (w, h) in [(480., 480.), (480., 1200.), (1000., 660.), (1440., 900.), (2560., 1300.), (3440., 700.)] {
        let k = fit(w, h);
        assert!(k <= 1.3 && STAGE.0 * k <= w + 0.01 && STAGE.1 * k <= h + 0.01, "{w}x{h}: {k}");
    }
}

// ---- in the window ----

fn launch(cx: &mut TestAppContext, server: bool, still: bool) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        cx.set_reduce_motion(still);
        crate::app::init(cx);
        crate::editor::init(cx);
        let url = "https://api.invalid";
        cx.set_global(Backend {
            server: server.then(|| url.to_string()),
            api: Arc::new(learning_skills_net::account::HttpAccount::new(url)),
            tokens: Arc::new(crate::account_client::MemoryTokens::default()),
            packs: Arc::new(learning_skills_net::packs::HttpPacks::new(url)),
        });
        ask_at_launch(cx);
    });
    ASKED.set(0);
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1000.), px(660.)));
    cx.run_until_parked();
    (ws, cx)
}

fn shown(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("welcome-screen").is_some()
}

/// `secs` go by, drawn on the way.
fn pass(secs: f64, cx: &mut VisualTestContext) {
    for _ in 0..(secs * 20.).round() as u32 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Press `key` and let it go.
fn tap(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
    cx.run_until_parked();
}

fn mark() -> Option<String> {
    crate::persistence::read_meta(FIRST_RUN_KEY)
}

fn title(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.current.and_then(|id| ws.lib(cx).get(id)).map(|d| d.title.text.clone()).unwrap_or_default())
}

#[gpui::test]
fn a_new_library_shows_it_and_the_example_opens_at_any_moment(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen");
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = launch(cx, false, false);
    assert!(shown(cx));
    assert_eq!(mark().as_deref(), Some("ask"), "not answered yet");
    assert!(cx.debug_bounds("welcome-sign-in").is_none(), "no server, no sign-in link");
    // The button is there from the first moment.
    click(cx, "welcome-open");
    assert_eq!(mark().as_deref(), Some("done"));
    pass(LEAVES - 0.1, cx);
    assert!(shown(cx), "still fading");
    pass(0.2, cx);
    assert!(!shown(cx));
    assert_eq!(title(&ws, cx), "Play the guitar");
    // The keys are the note's again.
    assert!(ws.update_in(cx, |ws, window, cx| ws.editor.read(cx).focus.is_focused(window)));
}

/// Leaving begins with the picture as it is, and nothing in it moves; what's
/// under it takes no clicks until it's gone.
#[gpui::test]
fn leaving_only_fades(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-fades");
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = launch(cx, true, false);
    pass(1.8, cx);
    let places = |cx: &mut VisualTestContext| ["welcome-screen", "welcome-words", "welcome-open", "welcome-sign-in"].map(|s| cx.debug_bounds(s).unwrap());
    let (before, was) = (places(cx), DRAWN.get());
    assert_eq!(was.there, 1.);
    tap(cx, "space");
    let asked = ASKED.get();
    pass(0.15, cx);
    let now = DRAWN.get();
    assert!(now.there > 0.5 && now.there < 0.9, "{now:?}");
    assert_eq!(Drawn { there: 1., ..now }, was, "nothing but the fade");
    pass(0.15, cx);
    let later = DRAWN.get();
    assert!(later.there > 0. && later.there < 0.5, "{later:?}");
    assert_eq!(Drawn { there: 1., ..later }, was, "nothing but the fade");
    assert_eq!(places(cx), before);
    assert!(ASKED.get() > asked, "it's drawn while it fades");
    let panel = ws.read_with(cx, |ws, _| ws.sidebar_open);
    cx.simulate_keystrokes("cmd-n");
    cx.simulate_click(point(px(60.), px(300.)), Modifiers::none());
    assert_eq!(title(&ws, cx), "Play the guitar");
    assert_eq!(ws.read_with(cx, |ws, _| ws.sidebar_open), panel);
    pass(0.2, cx);
    assert!(!shown(cx));
    assert_eq!(title(&ws, cx), "Play the guitar");
    let asked = ASKED.get();
    pass(1., cx);
    assert_eq!(ASKED.get(), asked, "and no more frames");
}

/// What was clicked while the screen's last bit goes keeps the keys.
#[gpui::test]
fn it_takes_no_keys_back_when_it_goes(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-focus");
    if motion::system_reduced() {
        return;
    }
    let (_ws, cx) = launch(cx, false, false);
    click(cx, "welcome-open");
    pass(0.3, cx);
    let other = cx.update(|window, cx| {
        let f = cx.focus_handle();
        window.focus(&f, cx);
        f
    });
    pass(0.2, cx);
    assert!(!shown(cx));
    assert!(cx.update(|window, _| other.is_focused(window)));
}

#[gpui::test]
fn return_opens_the_example_and_tab_goes_to_sign_in(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-keys");
    let (ws, cx) = launch(cx, true, true);
    let notes = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| (sidebar::flat_rows(ws, cx).len(), learning_skills_core::format::markdown::to_markdown(&ws.editor.read(cx).core.doc), ws.agent_open, ws.search.open));
    let before = notes(cx);
    assert!(cx.debug_bounds("welcome-sign-in").is_some(), "a server: the link is there");
    // Typing goes nowhere, least of all into the note behind.
    cx.simulate_input("x");
    // Nor do the app's own keys do anything out of sight.
    cx.simulate_keystrokes("cmd-n cmd-j cmd-k");
    cx.dispatch_action(crate::md_import::ImportMarkdown);
    cx.run_until_parked();
    assert!(!cx.did_prompt_for_paths(), "no file picker over it");
    assert!(shown(cx));
    assert_eq!(notes(cx), before);
    tap(cx, "tab");
    // A held key acts only once it's let go.
    cx.simulate_keystrokes("enter");
    assert!(shown(cx));
    tap(cx, "enter");
    assert!(!shown(cx) && cx.debug_bounds("first-run").is_some(), "the sign-in page");
    assert_eq!(mark().as_deref(), Some("ask"), "not answered yet");
    click(cx, "first-run-skip");
    assert_eq!(mark().as_deref(), Some("done"));
    assert_eq!(title(&ws, cx), "Play the guitar");
    assert_eq!(notes(cx), before);
}

#[gpui::test]
fn it_isnt_shown_again_nor_on_a_library_from_before(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-again");
    crate::persistence::open_library().unwrap();
    crate::persistence::write_meta(FIRST_RUN_KEY, "done");
    let (_ws, cx) = launch(cx, true, false);
    assert!(!shown(cx));
}

#[gpui::test]
fn under_reduce_motion_its_a_still_picture_and_leaves_at_once(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-still");
    let (ws, cx) = launch(cx, false, true);
    assert!(shown(cx));
    assert_eq!(ASKED.get(), 0, "no frames");
    tap(cx, "enter");
    assert!(!shown(cx), "without a movement");
    assert_eq!(ASKED.get(), 0);
    assert_eq!(mark().as_deref(), Some("done"));
    assert_eq!(title(&ws, cx), "Play the guitar");
}

/// It walks on from frame to frame, after an hour as at first; leaving
/// stops it where it is, and there are no frames once it's gone.
#[gpui::test]
fn it_walks_on_until_the_page_is_left(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-walks");
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = launch(cx, false, false);
    pass(1., cx);
    for (what, more) in [("at first", 0), ("after an hour", 3600)] {
        // As if it had opened that much earlier.
        let earlier = ws.update(cx, |ws, cx| {
            ws.packs.welcome.as_ref().unwrap().0.update(cx, |v, cx| {
                cx.notify();
                v.since = v.since.unwrap().checked_sub(Duration::from_secs(more));
                v.since.is_some()
            })
        });
        // (A Mac started less than an hour ago has no such moment.)
        if !earlier {
            return;
        }
        for _ in 0..10 {
            let (asked, was) = (ASKED.get(), DRAWN.get());
            pass(0.05, cx);
            assert!(ASKED.get() > asked && DRAWN.get().garden != was.garden, "{what} it stands still");
        }
        // (An act takes at most 6.4 s.)
        let walked = |cx: &mut VisualTestContext| ws.update(cx, |ws, cx| ws.packs.welcome.as_ref().unwrap().0.update(cx, |v, _| v.garden.walked()));
        let was = walked(cx);
        pass(9., cx);
        assert!(walked(cx) > was + 5., "{what} it doesn't walk");
    }
    tap(cx, "enter");
    pass(0.6, cx);
    assert!(!shown(cx));
    let asked = ASKED.get();
    pass(1., cx);
    assert_eq!(ASKED.get(), asked, "no frames once it's gone");
}

/// 60 frames a second on a 120 Hz screen too, also when it's drawn for
/// something else in between, as when the pointer moves.
#[gpui::test]
fn a_fast_screen_draws_every_other_frame(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-120");
    if motion::system_reduced() {
        return;
    }
    let (_ws, cx) = launch(cx, false, false);
    let mut frames = |hz: u64, between: bool| {
        let asked = ASKED.get();
        for i in 0..hz {
            cx.executor().advance_clock(Duration::from_micros(1_000_000 / hz));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            if between && i < 5 {
                cx.update(|window, _| window.refresh());
            }
            cx.run_until_parked();
        }
        ASKED.get() - asked
    };
    assert!((59..=61).contains(&frames(60, false)));
    assert!((59..=61).contains(&frames(120, false)));
    let n = frames(120, true);
    assert!((59..=66).contains(&n), "{n}");
}

/// Pointed at, it goes into its shell; the button is no part of it.
#[gpui::test]
fn it_hides_from_the_pointer(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-shy");
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = launch(cx, true, false);
    cx.update(|window, _| window.activate_window());
    let hidden = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.packs.welcome.as_ref().unwrap().0.read(cx).garden.hides());
    for at in ["welcome-open", "welcome-sign-in"] {
        let b = cx.debug_bounds(at).unwrap();
        cx.simulate_mouse_move(b.center(), None, Modifiers::none());
        pass(1., cx);
        assert!(!hidden(cx), "{at}");
    }
    cx.simulate_mouse_move(point(px(500.), px(520.)), None, Modifiers::none());
    pass(1., cx);
    assert!(hidden(cx));
}

/// Hidden, minimised, covered or on another Space: GPUI tells all of them as
/// one, and its clock stands still until it's seen again.
#[gpui::test]
fn out_of_sight_it_asks_for_no_frames_and_goes_on_where_it_was(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-hidden");
    if motion::system_reduced() {
        return;
    }
    let (_ws, cx) = launch(cx, false, false);
    pass(2., cx);
    for _ in 0..2 {
        // Drawn at the very moment it goes out of sight.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let (asked, was) = (ASKED.get(), DRAWN.get());
        cx.simulate_visibility_change(WindowVisibility::Hidden);
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(12_345));
        cx.run_until_parked();
        // Drawn for something else, it still stands.
        pass(0.5, cx);
        assert_eq!((ASKED.get(), DRAWN.get()), (asked, was), "out of sight");
        cx.simulate_visibility_change(WindowVisibility::Visible);
        cx.run_until_parked();
        assert_eq!(DRAWN.get(), was, "it goes on where it was");
        assert!(ASKED.get() > asked, "and asks for the next one");
        pass(0.5, cx);
        assert_ne!(DRAWN.get(), was, "and it moves again");
    }
}

#[gpui::test]
fn reduce_motion_turned_on_stops_it_whole(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-reduced");
    if motion::system_reduced() {
        return;
    }
    let (_ws, cx) = launch(cx, false, false);
    pass(2., cx);
    let walking = DRAWN.get().garden;
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.run_until_parked();
    let (asked, still) = (ASKED.get(), DRAWN.get());
    assert_ne!(still.garden, walking);
    // As in a garden that never moved: in its first place.
    let first = Garden::new(1).draw(1000., 660., 0., None, crate::theme::dark(), true);
    assert_eq!(still.garden, number(&first));
    cx.executor().advance_clock(Duration::from_secs(5));
    pass(0.5, cx);
    assert_eq!((ASKED.get(), DRAWN.get()), (asked, still));
}

/// At its own size, everything is where it was drawn; in the smallest
/// window and in a very wide one, all of it is inside and apart.
#[gpui::test]
fn the_words_and_buttons_are_in_their_places(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("welcome-screen-places");
    let (_ws, cx) = launch(cx, true, true);
    let open = cx.debug_bounds("welcome-open").unwrap();
    assert_eq!(open, Bounds::new(point(px(406.5), px(209.)), size(px(187.), px(48.))));
    let d = DRAWN.get();
    assert!(d.lines.iter().zip([112., 154., 181., 290.]).all(|(a, b)| (a - b).abs() < 0.01), "{d:?}");
    for (w, h) in [(1000., 660.), (480., 480.), (480., 1100.), (2560., 700.)] {
        cx.simulate_resize(size(px(w), px(h)));
        cx.run_until_parked();
        let page = cx.debug_bounds("welcome-screen").unwrap();
        assert_eq!(page.size, size(px(w), px(h)));
        let [words, open, link] = ["welcome-words", "welcome-open", "welcome-sign-in"].map(|s| cx.debug_bounds(s).unwrap());
        for b in [words, open, link] {
            assert!(b.left() >= px(16.) && (b.center().x - px(w / 2.)).abs() < px(1.), "{w}x{h}: {b:?} isn't in the middle");
        }
        assert!(words.bottom() < open.top() && open.bottom() < link.top(), "{w}x{h}: {words:?} {open:?} {link:?}");
        // Above the snail: its drawing is 100 wide and 74 high, and the
        // ground is at the bottom.
        let k = fit(w.into(), h.into());
        let feelers = f64::from(h) - (crate::snail_garden::GROUND_UP + 74. * crate::snail_garden::SIZE) * k;
        assert!(f64::from(f32::from(link.bottom())) < feelers, "{w}x{h}: {link:?} is on the snail, from {feelers}");
    }
}

/// The page on a new library, drawn off the screen.
#[cfg(target_os = "macos")]
fn headless(w: f32, h: f32) -> (gpui::HeadlessAppContext, WindowHandle<Workspace>) {
    use gpui::{AppContext as _, HeadlessAppContext};
    let mut cx = HeadlessAppContext::with_platform(Arc::new(gpui_platform_apple::AppleTextSystem::new()), Arc::new(crate::design::icons::Assets), || {
        Ok(Some(Box::new(gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new()?)))
    });
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        let url = "https://api.invalid";
        cx.set_global(Backend {
            server: Some(url.to_string()),
            api: Arc::new(learning_skills_net::account::HttpAccount::new(url)),
            tokens: Arc::new(crate::account_client::MemoryTokens::default()),
            packs: Arc::new(learning_skills_net::packs::HttpPacks::new(url)),
        });
        ask_at_launch(cx);
    });
    let window = cx.open_window(size(px(w), px(h)), |window, cx| cx.new(|cx| Workspace::new_in(window, cx))).unwrap();
    (cx, window)
}

/// The page as it's painted, to look at: by hand, `LSK_PICTURES=<folder>
/// cargo test --bin learning-skills-app -- --ignored welcome_as_pictures`.
/// Drawn off the screen, on a new library.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "makes pictures to look at"]
fn welcome_as_pictures() {
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for (look, w, h) in [("light", 1000., 660.), ("dark", 1000., 660.), ("light", 480., 480.), ("dark", 480., 480.), ("light", 1920., 900.), ("dark", 1920., 900.)] {
        let _dir = crate::persistence::TestDir::new("welcome-pictures");
        crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
        crate::persistence::write_meta("appearance", look);
        let (mut cx, window) = headless(w, h);
        let mut shoot = |what: &str, more: u64| {
            for _ in 0..more / 50 {
                cx.advance_clock(Duration::from_millis(50));
                cx.update(|cx| cx.refresh_windows());
                cx.run_until_parked();
            }
            cx.capture_screenshot(window.into()).unwrap();
            cx.capture_screenshot(window.into()).unwrap().save(to.join(format!("{look}-{w}x{h}-{what}.png"))).unwrap();
        };
        shoot("at-1.8s", 1800);
        shoot("at-3.2s", 1400);
        if h == 660. {
            for act in crate::snail_garden::ACTS {
                window.update(&mut cx, |ws, _, cx| ws.packs.welcome.as_ref().unwrap().0.update(cx, |v, _| v.garden.act(act))).unwrap();
                for _ in 0..200 {
                    cx.advance_clock(Duration::from_millis(50));
                    cx.update(|cx| cx.refresh_windows());
                    cx.run_until_parked();
                    if window.update(&mut cx, |ws, _, cx| ws.packs.welcome.as_ref().unwrap().0.read(cx).garden.acting()).unwrap() == Some(act) {
                        break;
                    }
                }
                for _ in 0..50 {
                    cx.advance_clock(Duration::from_millis(50));
                    cx.update(|cx| cx.refresh_windows());
                    cx.run_until_parked();
                }
                cx.capture_screenshot(window.into()).unwrap();
                cx.capture_screenshot(window.into()).unwrap().save(to.join(format!("{look}-{act:?}.png"))).unwrap();
            }
        }
        // Half gone.
        window.update(&mut cx, |ws, _, cx| ws.packs.welcome.as_ref().unwrap().0.update(cx, |v, cx| v.leave(cx))).unwrap();
        cx.advance_clock(Duration::from_millis(225));
        cx.update(|cx| cx.refresh_windows());
        cx.capture_screenshot(window.into()).unwrap();
        cx.capture_screenshot(window.into()).unwrap().save(to.join(format!("{look}-{w}x{h}-leaving.png"))).unwrap();
    }
}

/// What a frame of the walk costs this Mac's processor (up to where
/// the graphics chip takes over), by hand and with the app itself built fast:
/// `cargo test --config profile.dev.package.learning-skills-app.opt-level=1
/// --bin learning-skills-app -- --ignored --nocapture a_frame_of_the_walk`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "measures"]
fn a_frame_of_the_walk() {
    let _look = crate::design::theme_tests::hold_look();
    for (w, h) in [(1000., 660.), (1920., 1080.)] {
        let _dir = crate::persistence::TestDir::new("welcome-cost");
        crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
        let (mut cx, window) = headless(w, h);
        let mut frame = || {
            cx.advance_clock(Duration::from_millis(16));
            cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                let t = Instant::now();
                window.draw(cx).clear(cx);
                t.elapsed()
            })
            .unwrap()
        };
        (0..60).for_each(|_| _ = frame());
        let mut all: Vec<_> = (0..600).map(|_| frame()).collect();
        all.sort();
        println!("{w}x{h}: a frame takes {:?}, the slowest of twenty {:?}", all[300], all[570]);
    }
}
