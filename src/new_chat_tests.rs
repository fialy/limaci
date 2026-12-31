//! An empty chat: what's in the middle of it, and that it's there for
//! every kind of open note and in every size.

use super::*;
// (`super`'s `gpui::*` has a `test` of its own.)
use core::prelude::v1::test;
use crate::app::Provider;
use crate::helper_check::Helper;

/// A window with the panel open, on Claude Code that's ready, and a note
/// with words in it; the first chat's steps are over.
pub(crate) fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (Entity<Workspace>, &'a mut VisualTestContext, impl Sized + use<>) {
    open_as(cx, name, true)
}

/// `open`, for someone who never had a chat.
pub(crate) fn open_new<'a>(cx: &'a mut TestAppContext, name: &str) -> (Entity<Workspace>, &'a mut VisualTestContext, impl Sized + use<>) {
    open_as(cx, name, false)
}

fn open_as<'a>(cx: &'a mut TestAppContext, name: &str, over: bool) -> (Entity<Workspace>, &'a mut VisualTestContext, impl Sized + use<>) {
    let dir = crate::persistence::held_test_dir(name);
    if over {
        crate::persistence::write_meta("first_chat.steps", "over");
    }
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(1400.), px(900.)));
    note(&ws, "SYNC TEST A", "SYNC TEST words", cx);
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
        ws.helper = (Provider::Claude, Helper::Ready);
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    (ws, cx, dir)
}

/// A new note, open.
pub(crate) fn note(ws: &Entity<Workspace>, title: &str, text: &str, cx: &mut VisualTestContext) -> learning_skills_core::DocId {
    let id = ws.update_in(cx, |ws, window, cx| {
        let id = ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note(title, None).unwrap();
            if !text.is_empty() {
                sh.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(text);
            }
            crate::persistence::save_changes(&mut sh.library);
            id
        });
        ws.open(id, window, cx);
        id
    });
    cx.run_until_parked();
    id
}

pub(crate) fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} isn't drawn"))
}

/// The snail and the question, for a written, a titled and a blank note
/// and with none open; and no fixed suggestions.
#[gpui::test]
fn every_kind_of_open_note_has_the_same_middle(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-notes");
    for (title, text) in [("SYNC TEST B", "words"), ("SYNC TEST C", ""), ("", "")] {
        note(&ws, title, text, cx);
        assert_eq!(f32::from(bounds(cx, "agent-snail").size.width), SNAIL, "{title:?}");
        bounds(cx, "agent-question");
        assert!(cx.debug_bounds("agent-chip-0").is_none(), "{title:?}");
    }
    ws.update(cx, |ws, cx| {
        ws.current = None;
        cx.notify();
    });
    cx.run_until_parked();
    bounds(cx, "agent-snail");
}

/// In the middle of the room above the message field, in a wide and a
/// narrow panel; and in a window too low for it, reached by scrolling, its
/// top not cut off.
#[gpui::test]
fn it_s_in_the_middle_and_never_cut_off(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-middle");
    // Nothing under the question: no rows, and not the very first chat.
    forget(&ws, cx);
    ws.update(cx, |ws, cx| {
        let c = crate::persistence::ChatSummary { id: 1, title: "SYNC TEST".into(), created: 0, updated: 0 };
        ws.shared.update(cx, |s, _| s.chats = vec![c]);
        ws.chat.update(cx, |c, _| c.current_chat = Some(1));
    });
    for (width, height) in [(400., 900.), (640., 900.), (400., 320.)] {
        cx.simulate_resize(size(px(1400.), px(height)));
        ws.update(cx, |ws, cx| {
            ws.agent_width = width;
            cx.notify();
        });
        cx.run_until_parked();
        let (room, middle) = (bounds(cx, "agent-scroll"), bounds(cx, "agent-new-chat"));
        let (snail, words) = (bounds(cx, "agent-snail"), bounds(cx, "agent-question"));
        assert!((f32::from(snail.center().x - room.center().x)).abs() < 1., "{width}");
        assert!(snail.top() >= room.top() && words.top() > snail.bottom(), "{width} x {height}: {snail:?} {room:?}");
        let (above, below) = (snail.top() - middle.top(), middle.bottom() - words.bottom());
        assert!(f32::from(above - below).abs() < 1.5, "{width} x {height}: {above:?} {below:?}");
    }
}

/// Gone with the first message, and there again in the next new chat.
#[gpui::test]
fn it_s_there_only_while_nothing_is_said(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-first");
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.show_chat(None, vec![crate::agent_panel::Line::User("SYNC TEST".into())], None));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-snail").is_none());
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    cx.run_until_parked();
    bounds(cx, "agent-snail");
}

/// An AI that's missing, or none: what to do, as before, and no question
/// that nobody would answer.
#[gpui::test]
fn without_an_ai_it_says_what_to_do_instead(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-missing");
    for (p, h, there) in [
        (Provider::Claude, Helper::ClaudeMissing, "agent-check-again"),
        (Provider::Claude, Helper::ClaudeSignedOut, "agent-check-again"),
        (Provider::Ollama, Helper::OllamaNotRunning, "agent-check-again"),
        (Provider::Nobody, Helper::NoChoice, "agent-choose"),
    ] {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.provider = p);
            ws.helper = (p, h.clone());
            cx.notify();
        });
        cx.run_until_parked();
        bounds(cx, there);
        assert!(cx.debug_bounds("agent-question").is_none(), "{h:?}");
    }
    // Not known yet isn't missing.
    for h in [Helper::Checking, Helper::ClaudeUnsure] {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
            ws.helper = (Provider::Claude, h.clone());
            cx.notify();
        });
        cx.run_until_parked();
        bounds(cx, "agent-question");
        assert!(crate::ai_first::SAID.with(|s| s.borrow().0.starts_with("Claude Code: ")), "{h:?}");
    }
}

// ---- "Go on with" ----

/// The rows as they are now, and as many are drawn, under their label.
#[track_caller]
fn rows(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let all: Vec<_> = ws.read_with(cx, recent).into_iter().map(|r| (r.title, r.kind)).collect();
    let drawn = ["agent-recent-0", "agent-recent-1", "agent-recent-2", "agent-recent-3"].into_iter().filter(|n| cx.debug_bounds(n).is_some()).count();
    assert_eq!(drawn, all.len(), "{all:?}");
    assert_eq!(cx.debug_bounds("agent-go-on").is_some(), drawn > 0, "the label goes with them");
    all
}

fn titles(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    rows(ws, cx).into_iter().map(|r| r.0).collect()
}

/// Nothing opened before, as far as the window knows.
fn forget(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, _| ws.search.recent = Default::default());
}

fn chat(ws: &Entity<Workspace>, title: &str, cx: &mut VisualTestContext) -> i64 {
    use crate::agent_panel::Line;
    let id = crate::persistence::save_chat(None, title, &[Line::User("SYNC TEST".into()), Line::Assistant("ok".into())]).unwrap();
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.chats = crate::persistence::list_chats()));
    id
}

#[test]
fn two_notes_and_a_chat_or_more_of_one_kind() {
    for (notes, chats, want) in [(9, 9, (2, 1)), (3, 0, (3, 0)), (1, 9, (1, 2)), (0, 9, (0, 3)), (1, 1, (1, 1)), (2, 0, (2, 0)), (0, 0, (0, 0))] {
        assert_eq!(share(notes, chats), want, "{notes} notes, {chats} chats");
    }
}

#[test]
fn a_chat_s_day() {
    let now = 1_798_718_400; // 31 December 2026, 12:00 UTC
    assert_eq!(day(now, now), "today");
    assert_eq!(day(now - 86_400, now), "yesterday");
    assert!(day(now - 10 * 86_400, now).ends_with(" Dec"));
}

#[gpui::test]
fn the_rows_leave_out_what_is_open_deleted_or_locked(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-recent");
    forget(&ws, cx);
    assert!(rows(&ws, cx).is_empty(), "no label over nothing");
    for t in ["SYNC TEST 1", "SYNC TEST 2", "SYNC TEST 3"] {
        note(&ws, t, "words", cx);
    }
    let four = note(&ws, "", "words", cx);
    note(&ws, "SYNC TEST open", "words", cx);
    assert_eq!(titles(&ws, cx), ["Untitled", "SYNC TEST 3", "SYNC TEST 2"], "newest first, not the open one");
    chat(&ws, "SYNC TEST older chat", cx);
    chat(&ws, "SYNC TEST chat", cx);
    let now = rows(&ws, cx);
    assert_eq!(now.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["Untitled", "SYNC TEST 3", "SYNC TEST chat"]);
    assert_eq!(now.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["Note", "Note", "Chat, today"]);
    // Locked from the AI, then deleted.
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[four], true).unwrap());
    assert_eq!(titles(&ws, cx), ["SYNC TEST 3", "SYNC TEST 2", "SYNC TEST chat"]);
    let three = ws.read_with(cx, |ws, cx| ws.search.recent.iter().find(|&d| ws.lib(cx).get(d).unwrap().title.text == "SYNC TEST 3").unwrap());
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.remove(three)));
    assert_eq!(titles(&ws, cx), ["SYNC TEST 2", "SYNC TEST 1", "SYNC TEST chat"]);
    // One note left: chats fill up.
    ws.update(cx, |ws, cx| {
        let ids: Vec<_> = ws.search.recent.iter().filter(|&d| ws.lib(cx).contains(d) && ws.current != Some(d)).collect();
        ws.shared.update(cx, |sh, _| ids.into_iter().filter(|&d| d != four).skip(1).for_each(|d| sh.library.remove(d)));
    });
    assert_eq!(titles(&ws, cx), ["SYNC TEST 2", "SYNC TEST chat", "SYNC TEST older chat"]);
}

/// Each opens with a click or Return, and nothing is sent; the arrows go
/// from one to the next.
#[gpui::test]
fn a_row_opens_and_sends_nothing(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-opens");
    forget(&ws, cx);
    let one = note(&ws, "SYNC TEST 1", "words", cx);
    let two = note(&ws, "SYNC TEST 2", "words", cx);
    note(&ws, "SYNC TEST open", "words", cx);
    let saved = chat(&ws, "SYNC TEST chat", cx);
    assert_eq!(titles(&ws, cx), ["SYNC TEST 2", "SYNC TEST 1", "SYNC TEST chat"]);
    let at = bounds(cx, "agent-recent-0").center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(two));
    // Now "open" is the newest, and "1" the second.
    ws.update_in(cx, |ws, window, cx| ws.focus_agent(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab down");
    let on = ws.update_in(cx, |ws, window, cx| (0..ROWS).find(|&i| ws.sent.chip_focus(ROWS_AT + i, cx).is_focused(window)));
    assert_eq!(on, Some(1));
    let stroke = Keystroke::parse("enter").unwrap();
    cx.simulate_event(KeyDownEvent { keystroke: stroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(KeyUpEvent { keystroke: stroke });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(one));
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.is_empty() && !ws.chat.read(cx).busy()), "nothing sent");
    let at = bounds(cx, "agent-recent-2").center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert_eq!((c.current_chat, c.agent_log.len(), c.busy()), (Some(saved), 2, false));
    });
}

/// A long title is cut short; the row stays inside the panel.
#[gpui::test]
fn the_rows_fit_the_narrowest_panel(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-long");
    note(&ws, &"SYNC TEST a very long title ".repeat(8), "words", cx);
    note(&ws, "SYNC TEST open", "words", cx);
    ws.update(cx, |ws, cx| {
        ws.agent_width = crate::agent_panel::AGENT_MIN_W;
        cx.notify();
    });
    rows(&ws, cx);
    let (panel, row) = (bounds(cx, "agent-panel"), bounds(cx, "agent-recent-0"));
    assert!(row.left() > panel.left() && row.right() < panel.right() && f32::from(row.size.height) == 36., "{row:?} in {panel:?}");
}

/// Only while there's no chat at all; it opens the Help page.
#[gpui::test]
fn the_first_chat_leads_to_help(cx: &mut TestAppContext) {
    use crate::settings_overlay::{SECTIONS, Section, SettingsHost};
    let (ws, cx, _dir) = open(cx, "new-chat-voice");
    let at = bounds(cx, "agent-use-voice").center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| assert!(ws.settings().open && SECTIONS[ws.settings().section] == Section::Help));
    chat(&ws, "SYNC TEST chat", cx);
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-use-voice").is_none());
}

/// In a low window the keys bring the row they're on into view.
#[gpui::test]
fn the_keys_bring_a_row_into_view(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "new-chat-low");
    for t in ["SYNC TEST 1", "SYNC TEST 2", "SYNC TEST 3", "SYNC TEST open"] {
        note(&ws, t, "words", cx);
    }
    cx.simulate_resize(size(px(1400.), px(420.)));
    ws.update_in(cx, |ws, window, cx| ws.focus_agent(window, cx));
    cx.run_until_parked();
    assert!(bounds(cx, "agent-recent-2").bottom() > bounds(cx, "agent-scroll").bottom(), "below the edge");
    cx.simulate_keystrokes("tab down down");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let (room, row) = (bounds(cx, "agent-scroll"), bounds(cx, "agent-recent-2"));
    assert!(row.top() >= room.top() - px(1.) && row.bottom() <= room.bottom() + px(1.), "{row:?} in {room:?}");
}
