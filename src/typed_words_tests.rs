//! A title typed without Return is kept, however the note is left. Escape
//! drops it, as ever.

use crate::app::Workspace;
use crate::persistence::{self, TestDir};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (TestDir, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = TestDir::new(name);
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        // As `app_menu` does.
        cx.bind_keys([gpui::KeyBinding::new("cmd-q", crate::Quit, None)]);
        cx.on_action(|_: &crate::Quit, cx| crate::save_health::quit(cx));
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (dir, ws, cx)
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

/// Where the title is typed.
#[derive(Clone, Copy, Debug)]
enum Typed {
    NewNote,
    NewTab,
    /// An existing note's, at the top of its page.
    Page,
    /// An existing note's that isn't open, in the sidebar.
    Sidebar,
}

const ALL: [Typed; 4] = [Typed::NewNote, Typed::NewTab, Typed::Page, Typed::Sidebar];

/// How it's left.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Left {
    /// ⌘Q: the action, then what GPUI runs as the app ends.
    QuitKey,
    /// The Dock's Quit, a logout: only what GPUI runs as the app ends.
    QuitFromOutside,
    /// ⌘⇧W.
    CloseKey,
    /// The window's red button.
    CloseButton,
    OtherTab,
    OtherNote,
}

/// "Half a title" typed with real keys, nothing after it. The note, and
/// its title before.
fn half_a_title(ws: &Entity<Workspace>, cx: &mut VisualTestContext, typed: Typed) -> (DocId, String) {
    let make = |ws: &Entity<Workspace>, cx: &mut VisualTestContext, title: &str| {
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, _| {
                let id = sh.library.create_note(title, None).unwrap();
                persistence::save_changes(&mut sh.library);
                id
            })
        })
    };
    match typed {
        Typed::NewNote => keys(cx, "cmd-n"),
        Typed::NewTab => keys(cx, "cmd-t"),
        Typed::Page | Typed::Sidebar => {
            let id = make(ws, cx, "SYNC TEST old");
            ws.update_in(cx, |ws, window, cx| {
                let slot = if matches!(typed, Typed::Page) {
                    ws.open(id, window, cx);
                    None
                } else {
                    Some(crate::sidebar::Slot::Tree)
                };
                ws.start_rename(id, slot, window, cx);
            });
            cx.run_until_parked();
        }
    }
    cx.simulate_input("Half a title");
    let id = ws.read_with(cx, |ws, _| ws.renaming).expect("still being typed");
    let old = if matches!(typed, Typed::Page | Typed::Sidebar) { "SYNC TEST old" } else { "" };
    (id, old.into())
}

fn title(id: DocId) -> Option<String> {
    persistence::load().expect("the temporary library").get(id).map(|d| d.title.text.clone())
}

/// A note that isn't open here, nor being named.
fn another(ws: &Workspace, cx: &gpui::App) -> DocId {
    let lib = ws.lib(cx);
    let mut all = lib.roots().to_vec();
    all.extend(lib.roots().iter().flat_map(|&r| lib.children(r).to_vec()));
    all.into_iter().find(|&n| Some(n) != ws.current && Some(n) != ws.renaming).expect("another note")
}

fn leave(ws: Entity<Workspace>, cx: &mut VisualTestContext, how: Left) {
    match how {
        Left::QuitKey => {
            cx.simulate_keystrokes("cmd-q");
            assert!(!cx.has_pending_prompt(), "nothing to ask");
            cx.cx.app.borrow_mut().shutdown();
        }
        Left::QuitFromOutside => cx.cx.app.borrow_mut().shutdown(),
        Left::CloseKey => {
            // Held here, the window's workspace would outlive it.
            drop(ws);
            cx.simulate_keystrokes("cmd-shift-w");
        }
        Left::CloseButton => {
            assert!(cx.simulate_close(), "nothing to ask");
            // As the system does then.
            drop(ws);
            cx.update(|window, _| window.remove_window());
        }
        Left::OtherTab => {
            ws.update_in(cx, |ws, window, cx| {
                let other = another(ws, cx);
                ws.open_in_new_tab(other, true, window, cx);
                let i = ws.tabs.index_of(other).unwrap();
                ws.switch_tab(i, window, cx);
            });
            cx.run_until_parked();
        }
        Left::OtherNote => {
            ws.update_in(cx, |ws, window, cx| {
                let other = another(ws, cx);
                ws.open(other, window, cx);
            });
            cx.run_until_parked();
        }
    }
}

fn kept(cx: &mut TestAppContext, name: &str, typed: Typed, how: Left) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, name);
    let (id, old) = half_a_title(&ws, cx, typed);
    leave(ws, cx, how);
    let now = title(id);
    assert!(now.as_deref().is_some_and(|t| t.contains("Half a title")), "{typed:?}, {how:?}: {now:?}, was {old:?}");
}

macro_rules! kept {
    ($($name:ident: $typed:expr, $how:expr;)*) => {$(
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            kept(cx, stringify!($name), $typed, $how);
        }
    )*};
}

kept! {
    new_note_quit_key: Typed::NewNote, Left::QuitKey;
    new_note_quit_from_outside: Typed::NewNote, Left::QuitFromOutside;
    new_note_close_key: Typed::NewNote, Left::CloseKey;
    new_note_close_button: Typed::NewNote, Left::CloseButton;
    new_note_other_tab: Typed::NewNote, Left::OtherTab;
    new_note_other_note: Typed::NewNote, Left::OtherNote;
    new_tab_quit_key: Typed::NewTab, Left::QuitKey;
    new_tab_quit_from_outside: Typed::NewTab, Left::QuitFromOutside;
    new_tab_close_key: Typed::NewTab, Left::CloseKey;
    new_tab_close_button: Typed::NewTab, Left::CloseButton;
    new_tab_other_tab: Typed::NewTab, Left::OtherTab;
    new_tab_other_note: Typed::NewTab, Left::OtherNote;
    page_quit_key: Typed::Page, Left::QuitKey;
    page_quit_from_outside: Typed::Page, Left::QuitFromOutside;
    page_close_key: Typed::Page, Left::CloseKey;
    page_close_button: Typed::Page, Left::CloseButton;
    page_other_tab: Typed::Page, Left::OtherTab;
    page_other_note: Typed::Page, Left::OtherNote;
    sidebar_quit_key: Typed::Sidebar, Left::QuitKey;
    sidebar_quit_from_outside: Typed::Sidebar, Left::QuitFromOutside;
    sidebar_close_key: Typed::Sidebar, Left::CloseKey;
    sidebar_close_button: Typed::Sidebar, Left::CloseButton;
    sidebar_other_tab: Typed::Sidebar, Left::OtherTab;
    sidebar_other_note: Typed::Sidebar, Left::OtherNote;
}

/// One of two windows closed, by its key or its button, or the app quit
/// with the title in the window that isn't in front.
fn two_windows(cx: &mut TestAppContext, name: &str, typed: Typed, how: Left) {
    let _look = crate::design::theme_tests::hold_look();
    let mut second = cx.clone();
    let (_dir, a, acx) = open(cx, name);
    let first = a.read_with(acx, |ws, _| ws.current);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(first, window, cx));
    bcx.update(|window, _| window.activate_window());
    bcx.run_until_parked();
    let (id, _) = half_a_title(&b, bcx, typed);
    if how == Left::QuitKey {
        acx.update(|window, _| window.activate_window());
        leave(a, acx, how);
    } else {
        leave(b, bcx, how);
        acx.run_until_parked();
        a.read_with(acx, |ws, cx| assert!(ws.lib(cx).get(id).is_some_and(|d| d.title.text.contains("Half a title")), "the other window has it"));
    }
    let now = title(id);
    assert!(now.as_deref().is_some_and(|t| t.contains("Half a title")), "{typed:?}, {how:?}: {now:?}");
}

#[gpui::test]
fn one_of_two_windows_closed_by_its_key(cx: &mut TestAppContext) {
    two_windows(cx, "typed-two-key", Typed::NewNote, Left::CloseKey);
}

#[gpui::test]
fn one_of_two_windows_closed_by_its_button(cx: &mut TestAppContext) {
    two_windows(cx, "typed-two-button", Typed::NewNote, Left::CloseButton);
}

#[gpui::test]
fn one_of_two_windows_closed_while_renaming_in_its_sidebar(cx: &mut TestAppContext) {
    two_windows(cx, "typed-two-sidebar", Typed::Sidebar, Left::CloseButton);
}

#[gpui::test]
fn the_app_quit_from_the_other_window(cx: &mut TestAppContext) {
    two_windows(cx, "typed-two-quit", Typed::NewNote, Left::QuitKey);
}

/// The same note in both windows: its title typed in one, that window
/// closed, and words typed in the other don't bring the old title back.
fn the_same_note_in_two_windows(cx: &mut TestAppContext, name: &str, how: Left) {
    let _look = crate::design::theme_tests::hold_look();
    let mut second = cx.clone();
    let (_dir, a, acx) = open(cx, name);
    let id = a.read_with(acx, |ws, _| ws.current).unwrap();
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(id), window, cx));
    bcx.update(|window, _| window.activate_window());
    bcx.run_until_parked();
    b.update_in(bcx, |ws, window, cx| ws.start_rename(id, None, window, cx));
    bcx.run_until_parked();
    bcx.simulate_input("Half a title");
    leave(b, bcx, how);
    acx.run_until_parked();
    acx.update(|window, _| window.activate_window());
    a.update_in(acx, |ws, window, cx| ws.refocus_editor(window, cx));
    acx.run_until_parked();
    acx.simulate_input("k");
    a.update(acx, |ws, cx| ws.flush_current(cx));
    let now = title(id);
    assert!(now.as_deref().is_some_and(|t| t.contains("Half a title")), "{how:?}: {now:?}");
}

#[gpui::test]
fn the_same_note_in_two_windows_closed_by_its_key(cx: &mut TestAppContext) {
    the_same_note_in_two_windows(cx, "typed-same-key", Left::CloseKey);
}

#[gpui::test]
fn the_same_note_in_two_windows_closed_by_its_button(cx: &mut TestAppContext) {
    the_same_note_in_two_windows(cx, "typed-same-button", Left::CloseButton);
}

/// A chat's name typed in is kept at a quit; one only opened isn't written
/// over a newer one.
#[gpui::test]
fn a_chats_name_at_a_quit(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "typed-chat");
    let named = |id: i64| persistence::list_chats().into_iter().find(|c| c.id == id).map(|c| c.title).unwrap_or_default();
    let [one, two] = ["SYNC TEST one", "SYNC TEST two"].map(|t| persistence::save_chat(None, t, &[crate::agent_panel::Line::User("x".into())]).unwrap());
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.chats = persistence::list_chats()));
    // Its row has to be there for its field to have the keys.
    ws.update(cx, |ws, cx| ws.set_sidebar_tab(crate::sidebar::SidebarTab::Chats, cx));
    cx.run_until_parked();
    // Opened only, and renamed elsewhere meanwhile.
    ws.update_in(cx, |ws, window, cx| ws.start_chat_rename(one, window, cx));
    cx.run_until_parked();
    persistence::rename_chat(one, "SYNC TEST newer").unwrap();
    keys(cx, "cmd-q");
    assert_eq!(named(one), "SYNC TEST newer", "the newer name stays");
    ws.update_in(cx, |ws, window, cx| ws.start_chat_rename(two, window, cx));
    cx.run_until_parked();
    cx.simulate_input("Half a title");
    leave(ws, cx, Left::QuitFromOutside);
    assert!(named(two).contains("Half a title"));
}

/// Escape first: an existing note has its old title after a quit, and a
/// new one with nothing in it goes.
#[gpui::test]
fn escape_still_drops_what_was_typed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "typed-escape");
    let mut was = Vec::new();
    for typed in ALL.into_iter().filter(|t| !matches!(t, Typed::NewTab)) {
        let (id, old) = half_a_title(&ws, cx, typed);
        keys(cx, "escape");
        was.push((id, old));
    }
    leave(ws, cx, Left::QuitKey);
    for (id, old) in was {
        assert_eq!(title(id), (!old.is_empty()).then_some(old), "the old title, or no note");
    }
}

/// The save fails on the way out: the title counts as not saved, and it's
/// asked about, as other words are.
#[gpui::test]
fn a_title_that_cant_be_saved_is_asked_about(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "typed-fails");
    half_a_title(&ws, cx, Typed::NewNote);
    persistence::fail_saves_for_test(Some(persistence::TestFail::Save("SYNC TEST no".into())));
    cx.simulate_keystrokes("cmd-q");
    assert!(cx.has_pending_prompt(), "asked");
    cx.simulate_prompt_answer(crate::save_health::CANCEL);
    cx.run_until_parked();
    persistence::fail_saves_for_test(None);
}
