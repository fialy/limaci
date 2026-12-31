//! A title half typed is kept when what it's typed in goes: the tab, the
//! window, the app.

use crate::app::{Goes, Workspace};
use crate::persistence::{self, fail_saves_for_test, TestDir, TestFail};
use crate::sidebar::Slot;
use gpui::{Entity, Focusable, KeyBinding, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// ⌘W, of several tabs.
    Tab,
    /// ⌘W on the window's only tab.
    LastTab,
    CloseWindow,
    RedButton,
    /// ⌘Q, then the app's end.
    QuitKey,
    /// The Dock's Quit, a logout, a restart: the app's end alone.
    Outside,
}

const ENDS: [End; 6] = [End::Tab, End::LastTab, End::CloseWindow, End::RedButton, End::QuitKey, End::Outside];

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (TestDir, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = TestDir::new(name);
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", crate::Quit, None)]);
        // The app's end is `shutdown`, in `end`.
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

fn title(id: DocId) -> Option<String> {
    persistence::load().expect("the temporary library").get(id).map(|d| d.title.text.clone())
}

/// `text` typed over the title of `id`, in its note (`None`) or its row.
fn type_over(ws: &Entity<Workspace>, id: DocId, slot: Option<Slot>, text: &str, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| ws.start_rename(id, slot, window, cx));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| assert!(ws.rename_field.focus_handle(cx).is_focused(window), "{slot:?}"));
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input(text);
}

fn end(how: End, ws: Entity<Workspace>, cx: &mut VisualTestContext) {
    match how {
        End::Tab | End::LastTab => cx.simulate_keystrokes("cmd-w"),
        End::CloseWindow => cx.simulate_keystrokes("cmd-shift-w"),
        End::RedButton => assert!(cx.simulate_close()),
        End::QuitKey => cx.simulate_keystrokes("cmd-q"),
        End::Outside => {}
    }
    if matches!(how, End::QuitKey | End::Outside) {
        cx.cx.app.borrow_mut().shutdown();
        drop(ws);
    } else {
        drop(ws);
        cx.run_until_parked();
    }
}

/// `how`, each in an app of its own, with the note `made` readies.
fn kept(how: End, name: &str, cx: &mut TestAppContext, made: impl FnOnce(&Entity<Workspace>, &mut VisualTestContext) -> DocId) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, &format!("typed-title-{name}-{how:?}"));
    if how == End::Tab {
        keys(cx, "cmd-t");
    }
    let id = made(&ws, cx);
    let tabs = ws.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(tabs > 1, how == End::Tab, "{how:?}: {tabs} tabs");
    end(how, ws, cx);
    assert_eq!(title(id).as_deref(), Some("Half typ"), "{name}, {how:?}");
}

macro_rules! each_end {
    ($name:ident, $what:literal, $made:expr) => {
        mod $name {
            use super::*;
            #[gpui::test]
            fn tab(cx: &mut TestAppContext) {
                kept(ENDS[0], $what, cx, $made);
            }
            #[gpui::test]
            fn last_tab(cx: &mut TestAppContext) {
                kept(ENDS[1], $what, cx, $made);
            }
            #[gpui::test]
            fn close_window(cx: &mut TestAppContext) {
                kept(ENDS[2], $what, cx, $made);
            }
            #[gpui::test]
            fn red_button(cx: &mut TestAppContext) {
                kept(ENDS[3], $what, cx, $made);
            }
            #[gpui::test]
            fn quit_key(cx: &mut TestAppContext) {
                kept(ENDS[4], $what, cx, $made);
            }
            #[gpui::test]
            fn from_outside(cx: &mut TestAppContext) {
                kept(ENDS[5], $what, cx, $made);
            }
        }
    };
}

/// A note with one under it, open in the tab in front.
fn parent(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId) {
    let ids = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let top = sh.library.create_note("SYNC TEST top", None).unwrap();
            let under = sh.library.create_note("SYNC TEST under", Some(top)).unwrap();
            persistence::save_changes(&mut sh.library);
            (top, under)
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.open(ids.0, window, cx));
    cx.run_until_parked();
    ids
}

each_end!(a_new_note, "new", |ws, cx| {
    keys(cx, "cmd-n");
    let id = ws.read_with(cx, |ws, _| ws.current).unwrap();
    type_over(ws, id, None, "Half typ", cx);
    id
});
each_end!(an_old_note, "old", |ws, cx| {
    let (id, _) = parent(ws, cx);
    type_over(ws, id, None, "Half typ", cx);
    id
});
each_end!(in_the_right_list, "right", |ws, cx| {
    let (_, id) = parent(ws, cx);
    ws.update(cx, |ws, cx| {
        ws.subtree_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    type_over(ws, id, Some(Slot::Subtree), "Half typ", cx);
    id
});
each_end!(in_the_left_list, "left", |ws, cx| {
    let (_, id) = parent(ws, cx);
    type_over(ws, id, Some(Slot::Tree), "Half typ", cx);
    id
});

/// Another window, showing `id`.
fn another<'a>(cx: &'a mut TestAppContext, id: DocId) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (b, bcx) = cx.add_window_view(|window, cx| Workspace::new_window_in(Some(id), window, cx));
    bcx.run_until_parked();
    (b, bcx)
}

/// A title given elsewhere after the last key here is the newer one; with
/// a key after it, what's typed is.
#[gpui::test]
fn an_older_title_never_replaces_a_newer_one(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    for (key_after, outside, want) in [(false, false, "Newer"), (false, true, "Newer"), (true, false, "Half typed"), (true, true, "Half typed")] {
        let mut one = cx.clone();
        let (_dir, ws, cx) = open(&mut one, &format!("typed-title-newer-{key_after}-{outside}"));
        let (_, id) = parent(&ws, cx);
        type_over(&ws, id, Some(Slot::Tree), "Half typ", cx);
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, _| {
                sh.library.set_title(id, "Newer");
                persistence::save_changes(&mut sh.library);
            })
        });
        if key_after {
            cx.simulate_input("ed");
        }
        ws.update_in(cx, |ws, window, cx| {
            if outside {
                ws.keep_name(Goes::App, cx);
            } else {
                ws.name_before_leaving(Goes::App, window, cx);
            }
        });
        assert_eq!(title(id).as_deref(), Some(want), "a key after it: {key_after}");
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

/// The field only opened, nothing typed: a title from elsewhere stays.
#[gpui::test]
fn a_field_nobody_typed_in_changes_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "typed-title-untouched");
    let (id, _) = parent(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(id, None, window, cx));
    end(End::QuitKey, ws, cx);
    assert_eq!(title(id).as_deref(), Some("SYNC TEST top"));
}

/// The app's end with the note open in two windows, half named in one, in
/// its title or in a list: the other's last save hasn't the old title, and
/// keeps its words.
#[gpui::test]
fn another_window_showing_it_takes_the_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    for (slot, second_first) in [(None, false), (None, true), (Some(Slot::Tree), false), (Some(Slot::Tree), true)] {
        let (mut one, mut two) = (cx.clone(), cx.clone());
        let (_dir, ws, acx) = open(&mut one, &format!("typed-title-two-{}-{second_first}", slot.is_some()));
        let (id, other) = parent(&ws, acx);
        if slot.is_some() {
            ws.update_in(acx, |ws, window, cx| ws.open(other, window, cx));
        }
        let (b, bcx) = another(&mut two, id);
        ws.update_in(acx, |ws, window, cx| {
            ws.start_rename(id, slot, window, cx);
            ws.rename_field.update(cx, |f, cx| f.set_text("Half typ", cx));
        });
        let words = |b: &Entity<Workspace>, cx: &mut VisualTestContext| {
            b.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| {
                ed.core.insert("words");
                cx.notify();
            }));
        };
        if second_first {
            words(&b, bcx);
        }
        ws.update(acx, |ws, cx| {
            ws.keep_name(Goes::App, cx);
            ws.leave_for_good(cx);
        });
        if !second_first {
            words(&b, bcx);
        }
        b.update(bcx, |ws, cx| {
            ws.keep_name(Goes::App, cx);
            ws.leave_for_good(cx);
            ws.save_once_more(cx);
        });
        let lib = persistence::load().unwrap();
        let doc = lib.get(id).unwrap();
        assert_eq!(doc.title.text, "Half typ", "{slot:?} {second_first}");
        assert!(doc.blocks.iter().any(|b| b.text.text.contains("words")), "{slot:?} {second_first}");
        acx.update(|window, _| window.remove_window());
        bcx.update(|window, _| window.remove_window());
        bcx.run_until_parked();
    }
}

/// ⌘Q in one window: a title half typed in another counts too.
#[gpui::test]
fn the_quit_key_keeps_another_windows_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (mut one, mut two) = (cx.clone(), cx.clone());
    let (_dir, ws, acx) = open(&mut one, "typed-title-quit-two");
    let (id, _) = parent(&ws, acx);
    let (b, bcx) = another(&mut two, id);
    b.update_in(bcx, |ws, window, cx| {
        ws.start_rename(id, Some(Slot::Tree), window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("Half typ", cx));
    });
    acx.update(|_, cx| crate::save_health::quit(cx));
    assert_eq!(title(id).as_deref(), Some("Half typ"));
}

/// The title is what can't be saved: asked first, by the quit key, Close
/// Window and the red button; Cancel leaves the note with its new title,
/// and the keys in it.
#[gpui::test]
fn a_title_that_cant_be_saved_is_asked_about(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    for how in [End::QuitKey, End::CloseWindow, End::RedButton] {
        let mut one = cx.clone();
        let (_dir, ws, cx) = open(&mut one, &format!("typed-title-fails-{how:?}"));
        let (id, _) = parent(&ws, cx);
        type_over(&ws, id, None, "Half typ", cx);
        fail_saves_for_test(Some(TestFail::Save("disk I/O error".into())));
        match how {
            End::QuitKey => cx.simulate_keystrokes("cmd-q"),
            End::CloseWindow => cx.simulate_keystrokes("cmd-shift-w"),
            _ => assert!(!cx.simulate_close(), "the window stays"),
        }
        cx.run_until_parked();
        assert!(cx.has_pending_prompt(), "{how:?}: he's asked");
        cx.simulate_prompt_answer(crate::save_health::CANCEL);
        cx.run_until_parked();
        ws.update_in(cx, |ws, window, cx| {
            assert_eq!(ws.lib(cx).get(id).unwrap().title.text, "Half typ");
            assert!(ws.editor.focus_handle(cx).is_focused(window), "{how:?}");
        });
        fail_saves_for_test(None);
        ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| persistence::save_changes(&mut s.library)));
        assert_eq!(title(id).as_deref(), Some("Half typ"));
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

fn words(newer: &str) -> String {
    format!("Renamed while you were typing: \u{201C}{newer}\u{201D} was kept, \u{201C}Half typ\u{201D} was dropped.")
}

/// Typed here, then given another title elsewhere, with no key after.
fn overtaken(ws: &Entity<Workspace>, id: DocId, slot: Option<Slot>, newer: &str, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.start_rename(id, slot, window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("Half typ", cx));
        ws.shared.update(cx, |sh, _| {
            sh.library.set_title(id, newer);
            persistence::save_changes(&mut sh.library);
        });
    });
}

fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| {
        let ed = ws.editor.read(cx);
        ed.notice.clone().into_iter().chain(ed.waiting_texts()).filter(|n| n.starts_with("Renamed while")).collect()
    })
}

/// The title that lost is said: here when only the note goes, in the other
/// window when this one does, else at the next launch, once.
#[gpui::test]
fn a_dropped_title_is_said(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (mut one, mut two, mut three, mut four) = (cx.clone(), cx.clone(), cx.clone(), cx.clone());
    let (_dir, ws, acx) = open(&mut one, "typed-title-said");
    let (id, other) = parent(&ws, acx);
    overtaken(&ws, id, None, "Newer", acx);
    ws.update_in(acx, |ws, window, cx| ws.open(other, window, cx));
    acx.run_until_parked();
    assert_eq!((title(id).as_deref(), said(&ws, acx)), (Some("Newer"), vec![words("Newer")]), "another note opened");

    let (b, bcx) = another(&mut two, other);
    overtaken(&b, id, Some(Slot::Tree), "Newer 2", bcx);
    bcx.simulate_keystrokes("cmd-shift-w");
    drop(b);
    acx.run_until_parked();
    assert_eq!(said(&ws, acx), [words("Newer"), words("Newer 2")], "the window closed: the other says it");

    overtaken(&ws, id, Some(Slot::Tree), "Newer 3", acx);
    ws.update(acx, |ws, cx| _ = ws.keep_name(Goes::App, cx));
    assert_eq!(said(&ws, acx).len(), 2, "quitting: nobody left to say it to");
    assert_eq!(title(id).as_deref(), Some("Newer 3"));
    assert!(persistence::read_meta(persistence::TITLES_DROPPED).is_some_and(|v| v.contains("Newer 3")), "kept for it");
    let (c, ccx) = another(&mut three, other);
    c.update(ccx, |ws, cx| ws.launch_notices(cx));
    assert_eq!(said(&c, ccx), [words("Newer 3")]);
    assert!(persistence::read_meta(persistence::TITLES_DROPPED).is_none(), "gone once said");
    let (d, dcx) = another(&mut four, other);
    d.update(dcx, |ws, cx| ws.launch_notices(cx));
    assert!(said(&d, dcx).is_empty(), "once");
}

/// Asked about a failed save, he cancels the quit: it's said here, now.
#[gpui::test]
fn a_dropped_title_is_said_when_the_quit_is_cancelled(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (mut one, mut two) = (cx.clone(), cx.clone());
    let (_dir, ws, cx) = open(&mut one, "typed-title-cancel");
    let (id, other) = parent(&ws, cx);
    overtaken(&ws, id, Some(Slot::Tree), "Newer", cx);
    fail_saves_for_test(Some(TestFail::Save("database or disk is full".into())));
    ws.update_in(cx, |ws, window, cx| {
        ws.shared.update(cx, |sh, _| sh.library.set_title(other, "Unsaved"));
        ws.before_leaving(window, cx, |_, _| panic!("he cancels"));
    });
    assert!(cx.has_pending_prompt() && said(&ws, cx).is_empty());
    cx.simulate_prompt_answer(crate::save_health::CANCEL);
    cx.run_until_parked();
    fail_saves_for_test(None);
    assert_eq!(said(&ws, cx), [words("Newer")]);
    let (b, bcx) = another(&mut two, other);
    b.update(bcx, |ws, cx| ws.launch_notices(cx));
    assert!(said(&b, bcx).is_empty(), "once");
}

/// The Dock's Quit, a logout: with a title half typed, a save that would
/// fail is found out before macOS ends the app, and asked about.
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_quit_from_outside_asks_when_the_title_cant_be_saved(cx: &mut TestAppContext) {
    use crate::quit_request::{install, listen, macos_asks};
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "typed-title-outside-fails");
    let (id, _) = parent(&ws, cx);
    install();
    cx.update(|_, cx| listen(true, cx));
    type_over(&ws, id, None, "Half typ", cx);
    assert!(macos_asks(), "it can be saved: at once");
    fail_saves_for_test(Some(TestFail::Save("disk I/O error".into())));
    assert!(!macos_asks(), "not now");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "he's asked");
    cx.simulate_prompt_answer(crate::save_health::CANCEL);
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| assert_eq!(ws.lib(cx).get(id).unwrap().title.text, "Half typ"));
    fail_saves_for_test(None);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| persistence::save_changes(&mut s.library)));
    assert_eq!(title(id).as_deref(), Some("Half typ"));
}

/// Another name takes the one field: what was typed in it stays.
#[gpui::test]
fn naming_something_else_keeps_what_was_typed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "typed-title-next");
    let (id, under) = parent(&ws, cx);
    let chat = persistence::save_chat(None, "SYNC TEST chat", &[crate::agent_panel::Line::User("x".into())]).unwrap();
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.chats = persistence::list_chats()));
    let named = || persistence::list_chats().into_iter().find(|c| c.id == chat).unwrap().title;
    // A chat, then a note.
    type_over(&ws, id, None, "Half typ", cx);
    // (The chat's field shows in the Chats list only: in one step, so the
    // keys leaving the title's field don't end it.)
    ws.update_in(cx, |ws, window, cx| {
        ws.start_chat_rename(chat, window, cx);
        assert_eq!(title(id).as_deref(), Some("Half typ"));
        ws.rename_field.update(cx, |f, cx| f.set_text("A chat", cx));
        ws.start_rename(under, Some(Slot::Tree), window, cx);
    });
    assert_eq!(named(), "A chat");
    // A chat with a newer name by now keeps that one, and it's said.
    ws.update_in(cx, |ws, window, cx| {
        ws.start_chat_rename(chat, window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("Half typ", cx));
        persistence::rename_chat(chat, "Newer").unwrap();
        ws.shared.update(cx, |sh, _| sh.chats = persistence::list_chats());
        ws.keep_name(Goes::Note, cx);
    });
    assert_eq!((named().as_str(), said(&ws, cx)), ("Newer", vec![words("Newer")]));
}

/// The save tried before a quit leaves nothing behind.
#[test]
fn a_tried_save_stores_nothing() {
    let _dir = persistence::held_test_dir("typed-title-try");
    let rows = || {
        let c = persistence::open().unwrap();
        let mut s = c.prepare("SELECT key || '=' || value FROM meta ORDER BY key").unwrap();
        let all: Vec<String> = s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        all
    };
    let before = rows();
    assert!(persistence::takes_a_save());
    assert_eq!(rows(), before);
    assert!(persistence::save_failure().is_none());
    // Somebody else is writing: that's no failure.
    let other = persistence::open().unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let start = std::time::Instant::now();
    assert!(!persistence::takes_a_save());
    assert!(start.elapsed() < std::time::Duration::from_secs(2), "a quit doesn't wait for it");
    assert!(persistence::save_failure().is_none());
}
