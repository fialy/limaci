//! Search inside the chats, on a temporary library
//! (`persistence::TestDir`): never the real one.

use super::{ChatSearch, FRAMES, Said, UNDER_TOP, line_with, shown_text, snippet};
use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::persistence::{ChatSummary, TestDir, save_chat};
use gpui::{Entity, TestAppContext, VisualTestContext, px};
use learning_skills_core::search::query_words;

fn words(q: &str) -> Vec<String> {
    query_words(q)
}

#[test]
fn a_reply_is_searched_as_it_is_drawn() {
    let l = Line::Assistant("Hold the **bow** so, see [the page](https://example.com/zebra).\n\n| a | b |\n|---|---|\n| cello | x |".into());
    let t = shown_text(&l).unwrap();
    assert!(t.contains("the bow so, see the page"), "without its marks: {t}");
    assert!(t.contains("cello"), "a table's cells");
    assert!(!t.contains("zebra"), "not a link's address, which isn't seen");
    let svg = shown_text(&Line::Assistant("A bow:\n\n```svg\n<svg width=\"9\"></svg>\n```\n\n```rust\nlet width = 1;\n```".into())).unwrap();
    assert!(!svg.contains("<svg") && svg.contains("let width"), "a drawing is a picture, code is read: {svg}");
    assert!(shown_text(&Line::System("bow".into())).is_none() && shown_text(&Line::Error("bow".into())).is_none());
}

#[test]
fn the_last_message_with_every_word_is_the_one() {
    let log = [Line::User("Bow grip".into()), Line::Assistant("The GRIP of a bow.".into()), Line::User("grip".into()), Line::Assistant("bow".into())];
    assert_eq!(line_with(&log, &words("bow grip")), Some(1), "both in one message, case ignored");
    assert_eq!(line_with(&log, &words("grip")), Some(2));
    assert_eq!(line_with(&log, &words("violin")), None);
    assert_eq!(line_with(&log, &[]), None);
}

#[test]
fn the_piece_shown_has_the_words() {
    assert_eq!(snippet("Short bow", &words("bow")), "Short bow");
    let long = format!("{} the bow\nis h\u{e9}ld {}", "before ".repeat(20), "after ".repeat(40));
    let s = snippet(&long, &words("bow"));
    assert!(s.starts_with('\u{2026}') && s.ends_with('\u{2026}'), "{s}");
    assert!(s.contains("the bow is h\u{e9}ld"), "on one line: {s}");
    assert!(s.find("bow").unwrap() < 24, "near its start, in view: {s}");
    // One long word before it, and letters longer than a byte.
    let s = snippet(&format!("{}bow", "\u{e9}".repeat(50)), &words("bow"));
    assert!(s.contains("bow"), "{s}");
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (ws, cx)
}

/// Twelve chats, titled only by a number. The fourth is long, with a word
/// near its start that no title has.
fn chats(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<i64> {
    let ids = (0..12)
        .map(|i| {
            let mut log = vec![Line::User(format!("SYNC TEST question {i}"))];
            if i == 4 {
                log.push(Line::Assistant(format!("{}The **spiccato** bow bounces.\n\n{}", "First.\n\n".repeat(30), "More.\n\n".repeat(30))));
                for n in 0..20 {
                    log.push(Line::User(format!("And {n}?")));
                    log.push(Line::Assistant("Then this.\n\nAnd that.".into()));
                }
            }
            save_chat(None, &format!("SYNC TEST {i}"), &log).unwrap()
        })
        .collect();
    ws.update_in(cx, |ws, window, cx| {
        ws.shared.update(cx, |sh, _| sh.chats = crate::persistence::list_chats());
        ws.open_history(window, cx);
    });
    cx.run_until_parked();
    ids
}

fn shown(s: String, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(Box::leak(s.into_boxed_str())).is_some()
}

fn marks(ws: &Entity<Workspace>, line: usize, cx: &mut VisualTestContext) -> usize {
    ws.read_with(cx, |ws, cx| ws.reply_views[&line].editor.read(cx).marks().len())
}

/// A word said in a chat finds it, with the piece that has it; Return
/// opens the chat at that message, its word marked. A message sent, or
/// the chat opened again without a search, has no marks.
#[gpui::test]
fn a_word_said_in_a_chat_opens_it_there(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("chat-search-inside");
    let (ws, cx) = open(cx);
    let ids = chats(&ws, cx);
    cx.simulate_input("SPICCATO bow");
    cx.run_until_parked();
    assert!(shown(format!("ai-history-{}", ids[4]), cx), "found by what was said");
    assert!(shown(format!("ai-history-{}-detail", ids[4]), cx), "with the piece that has it");
    assert!(!shown(format!("ai-history-{}", ids[3]), cx), "the others aren't there");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat), Some(ids[4]));
    assert_eq!(marks(&ws, 1, cx), 1, "the word is marked");
    // A test's window has no frames of its own.
    let mut frames = 0;
    while cx.update(|window, cx| window.simulate_next_frame(cx)) > 0 {
        cx.run_until_parked();
        frames += 1;
        assert!(frames <= FRAMES, "it comes to rest");
    }
    let (top, room, follow) = ws.read_with(cx, |ws, cx| {
        let top = ws.reply_views[&1].editor.read(cx).marked_top(&words("spiccato bow")).unwrap();
        (top, ws.agent_scroll.bounds(), ws.agent_follow)
    });
    assert!((top - room.top() - px(UNDER_TOP)).abs() < px(2.), "in view, near the top: {top:?} in {room:?}");
    assert!(!follow, "and the end isn't followed");

    // The reply is read again, as while it streams: marked again.
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            let Line::Assistant(t) = &mut c.agent_log[1] else { panic!() };
            t.push_str("\n\nA **spiccato** again.");
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(marks(&ws, 1, cx), 2, "the new one too");

    // The same chat again, by words its first message has too: that's
    // where it opens, and the ones from before aren't marked.
    ws.update_in(cx, |ws, window, cx| ws.open_history(window, cx));
    cx.run_until_parked();
    cx.simulate_input("test 4");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat), Some(ids[4]));
    assert_eq!(marks(&ws, 1, cx), 0, "not marked any more");
    assert_eq!(marks(&ws, 0, cx), 1, "the first message is");

    // Picked with nothing typed: as it always opened.
    ws.update_in(cx, |ws, window, cx| ws.open_history(window, cx));
    cx.run_until_parked();
    assert!(!shown(format!("ai-history-{}-detail", ids[4]), cx), "no piece from the last search");
    ws.update_in(cx, |ws, window, cx| ws.pick_chat(ids[4], window, cx));
    cx.run_until_parked();
    assert_eq!(marks(&ws, 0, cx), 0, "nothing marked");

    // Ten chats have no search field: nor what the last search found.
    ws.update_in(cx, |ws, window, cx| ws.open_history(window, cx));
    cx.simulate_input("spiccato");
    cx.run_until_parked();
    assert!(shown(format!("ai-history-{}-detail", ids[4]), cx));
    ws.update_in(cx, |ws, window, cx| {
        ws.shared.update(cx, |sh, _| sh.chats.retain(|c| c.id != ids[0] && c.id != ids[1]));
        ws.open_history(window, cx);
    });
    cx.run_until_parked();
    assert!(shown(format!("ai-history-{}", ids[4]), cx));
    assert!(!shown(format!("ai-history-{}-detail", ids[4]), cx), "as the rows were before");
}

/// Chats found by their titles stay first, so the row that's lit doesn't
/// become another chat when the chats have been read.
#[test]
fn titles_come_first_then_what_was_said() {
    let chat = |id: i64, title: &str, updated: i64| ChatSummary { id, title: title.into(), created: updated, updated };
    let all = [chat(1, "Bow", 10), chat(2, "Scales", 30), chat(3, "Chords", 40)];
    let said = |t: &str| vec![Said { text: t.into(), lower: t.to_lowercase() }];
    let mut s = ChatSearch { said: Some([(1, said("bow")), (2, said("The bow")), (3, said("Bow it")), (9, said("bow"))].into()), ..Default::default() };
    s.search("bow");
    let ids: Vec<i64> = s.with_said(vec![all[0].clone()], &all).iter().map(|c| c.id).collect();
    assert_eq!(ids, [1, 3, 2], "each once, and none that isn't listed (9)");
    s.search("");
    assert!(s.piece(1).is_none() && s.with_said(Vec::new(), &all).is_empty(), "nothing typed, nothing found in them");
}
