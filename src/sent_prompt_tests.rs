//! Long messages of his in the AI panel: six rows and "Show more", from
//! nine rows on.

use super::*;
use gpui::{Entity, TestAppContext, VisualTestContext};
// `gpui::*` has a `test` of its own.
use std::prelude::v1::test;

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1400.), px(900.)));
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    (ws, cx)
}

fn say(ws: &Entity<Workspace>, line: Line, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.chat_line(line, cx));
    next_frame(cx);
}

fn next_frame(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn at(name: String, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(name.into_boxed_str()))
}

fn text_h(i: usize, cx: &mut VisualTestContext) -> f32 {
    f32::from(at(format!("agent-message-{i}"), cx).expect("the message").size.height)
}

fn lines(n: usize) -> String {
    (1..=n).map(|i| format!("SYNC TEST {i}")).collect::<Vec<_>>().join("\n")
}

#[test]
fn eight_rows_stay_whole_and_nine_show_six() {
    assert_eq!(shape_of(8, false, 22.), Shape { text: 176., cut: false, foot: false });
    assert_eq!(shape_of(9, false, 22.), Shape { text: 132., cut: true, foot: true });
    assert_eq!(shape_of(9, true, 22.), Shape { text: 198., cut: false, foot: true });
}

/// Eight rows are whole; nine are folded, in a reopened chat's old
/// messages as in new ones. A click opens and folds; Copy has every word.
#[gpui::test]
fn a_long_message_folds_and_opens(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-folds");
    let (ws, cx) = open(cx);
    say(&ws, Line::User(lines(8)), cx);
    say(&ws, Line::User(lines(9)), cx);
    let m = 2. * crate::editor::render::plain_margin();
    assert_eq!(text_h(0, cx), 8. * 22. + m);
    assert!(at("agent-prompt-more-0".into(), cx).is_none());
    let folded = 6. * 22. + 1.5 * m + FOOT_GAP + FOOT;
    assert_eq!(text_h(1, cx), folded);
    let more = at("agent-prompt-more-1".into(), cx).expect("Show more");
    let bubble = ws.read_with(cx, |ws, _| ws.sent.bubble(1).get().unwrap());
    assert!(more.bottom() <= bubble.bottom() && more.left() >= bubble.left() && more.right() <= bubble.right(), "in the bubble: {more:?} in {bubble:?}");
    cx.simulate_click(more.center(), Modifiers::none());
    next_frame(cx);
    assert_eq!(text_h(1, cx), 9. * 22. + 1.5 * m + FOOT_GAP + FOOT);
    let less = at("agent-prompt-less-1".into(), cx).expect("Show less");
    ws.update(cx, |ws, cx| ws.copy_reply(1, cx));
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()), Some(lines(9)));
    cx.simulate_click(less.center(), Modifiers::none());
    next_frame(cx);
    assert_eq!(text_h(1, cx), folded);
    ws.update(cx, |ws, cx| ws.copy_reply(1, cx));
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()), Some(lines(9)), "every word, folded too");
}

/// A column of single digits: the bubble is as wide as its button, open
/// and folded alike.
#[gpui::test]
fn a_narrow_message_has_room_for_its_button(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-narrow");
    let (ws, cx) = open(cx);
    say(&ws, Line::User("1\n2\n3\n4\n5\n6\n7\n8\n9".into()), cx);
    let bubble = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.sent.bubble(0).get().unwrap());
    let folded = bubble(cx);
    let more = at("agent-prompt-more-0".into(), cx).unwrap();
    assert!(more.right() <= folded.right() - px(PAD_X) + px(1.), "{more:?} in {folded:?}");
    cx.simulate_click(more.center(), Modifiers::none());
    next_frame(cx);
    let less = at("agent-prompt-less-0".into(), cx).unwrap();
    let open = bubble(cx);
    assert!(less.right() <= open.right() - px(PAD_X) + px(1.), "{less:?} in {open:?}");
    assert_eq!((open.left(), open.right()), (folded.left(), folded.right()));
}

/// Rows as wrapped at the panel's width, not lines: folded in a narrow
/// panel, whole in a wide one, right in the first frame of each.
#[gpui::test]
fn the_panels_width_decides(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-width");
    let (ws, cx) = open(cx);
    // As few words as fold in the narrowest.
    ws.update_in(cx, |ws, window, _| ws.set_agent_width(crate::agent_panel::AGENT_MIN_W, window, false));
    for n in 1.. {
        assert!(n < 60, "it never folds");
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.agent_log.clear()));
        say(&ws, Line::User("SYNC TEST some words that go on. ".repeat(n).trim().into()), cx);
        if at("agent-prompt-more-0".into(), cx).is_some() {
            break;
        }
    }
    for (w, folds) in [(crate::agent_panel::AGENT_MIN_W, true), (crate::agent_panel::AGENT_MAX_W, false), (crate::agent_panel::AGENT_MIN_W, true)] {
        ws.update_in(cx, |ws, window, cx| {
            ws.set_agent_width(w, window, false);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(at("agent-prompt-more-0".into(), cx).is_some(), folds, "{w} wide");
    }
}

/// Its button from the keys: Return and Space.
#[gpui::test]
fn return_and_space_open_and_fold(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-keys");
    let (ws, cx) = open(cx);
    say(&ws, Line::User(lines(20)), cx);
    ws.update_in(cx, |ws, window, cx| {
        let f = ws.sent.focus.borrow().get(&0).cloned().unwrap();
        window.focus(&f, cx);
    });
    next_frame(cx);
    for (key, open) in [("enter", true), ("space", false), ("space", true), ("enter", false)] {
        cx.simulate_keystrokes(key);
        next_frame(cx);
        cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
        next_frame(cx);
        assert_eq!(at("agent-prompt-less-0".into(), cx).is_some(), open, "{key}");
    }
}

/// Tab from the field goes through them from the top, and back to the
/// field; Shift-Tab to the nearest first. Each is in view. A short
/// message's isn't there to reach.
#[gpui::test]
fn tab_reaches_them_from_the_field(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-tab");
    // Where the text goes was said, or its link would be a stop as well.
    crate::where_goes::sent_to(crate::app::Provider::Claude);
    let (ws, cx) = open(cx);
    for line in [Line::User(lines(20)), Line::Assistant("SYNC TEST an answer.\n\n".repeat(60)), Line::User(lines(2)), Line::User(lines(20))] {
        say(&ws, line, cx);
    }
    let field = ws.read_with(cx, |ws, cx| ws.agent_field.focus_handle(cx));
    cx.update(|window, cx| window.focus(&field, cx));
    next_frame(cx);
    for (key, on) in [("tab", Some(0)), ("tab", Some(3)), ("tab", None), ("shift-tab", Some(3)), ("shift-tab", Some(0)), ("shift-tab", None)] {
        cx.simulate_keystrokes(key);
        next_frame(cx);
        let now = cx.update(|window, cx| {
            let ws = ws.read(cx);
            ws.sent.focus.borrow().iter().find(|(_, f)| f.is_focused(window)).map(|(&i, _)| i)
        });
        assert_eq!(now, on, "{key}");
        match on {
            Some(i) => {
                let room = cx.debug_bounds("agent-scroll").unwrap();
                let more = at(format!("agent-prompt-more-{i}"), cx).unwrap();
                assert!(more.top() >= room.top() - px(1.) && more.bottom() <= room.bottom() + px(1.), "{key}: {more:?} in {room:?}");
            }
            None => assert!(cx.update(|window, _| field.is_focused(window)), "{key}: the field"),
        }
    }
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "", "no tab typed");
    cx.simulate_keystrokes("shift-tab enter");
    next_frame(cx);
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
    next_frame(cx);
    assert!(at("agent-prompt-less-3".into(), cx).is_some(), "Return opens it");
}

/// "Show less" far down a long message: its top is in view after.
#[gpui::test]
fn show_less_keeps_its_top_in_view(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-less");
    let (ws, cx) = open(cx);
    say(&ws, Line::User(lines(120)), cx);
    say(&ws, Line::Assistant("SYNC TEST an answer.\n\n".repeat(60)), cx);
    ws.update(cx, |ws, cx| {
        ws.toggle_prompt(0, cx);
        ws.agent_scroll.set_offset(point(px(0.), px(0.)));
    });
    next_frame(cx);
    let less = at("agent-prompt-less-0".into(), cx).unwrap();
    let room = cx.debug_bounds("agent-scroll").unwrap();
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.set_offset(point(px(0.), room.center().y - less.center().y));
        cx.notify();
    });
    next_frame(cx);
    let less = at("agent-prompt-less-0".into(), cx).unwrap();
    assert!(room.contains(&less.center()));
    cx.simulate_click(less.center(), Modifiers::none());
    next_frame(cx);
    let bubble = ws.read_with(cx, |ws, _| ws.sent.bubble(0).get().unwrap());
    assert_eq!(bubble.top(), room.top(), "its top is at the room's");
}

/// Another chat's messages are folded, whatever was open in this one.
#[gpui::test]
fn another_chat_starts_folded(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-other-chat");
    let (ws, cx) = open(cx);
    say(&ws, Line::User(lines(20)), cx);
    ws.update(cx, |ws, cx| ws.toggle_prompt(0, cx));
    next_frame(cx);
    assert!(at("agent-prompt-less-0".into(), cx).is_some());
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| _ = c.new_chat(cx));
        cx.notify();
    });
    cx.run_until_parked();
    say(&ws, Line::User(lines(20)), cx);
    assert!(at("agent-prompt-more-0".into(), cx).is_some());
}

/// With the steps as a pill: the message stays where it is for the whole
/// turn while the pill goes down under the text, and past the bottom with
/// it; its state is said once, in the pill or then above the field.
#[gpui::test]
fn the_message_stays_while_the_pill_goes_down(cx: &mut TestAppContext) {
    use crate::agent_panel::ClaudeEvent;
    use crate::chat::RunEvent;
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-pill");
    let (ws, cx) = open(cx);
    say(&ws, Line::User("SYNC TEST before".into()), cx);
    say(&ws, Line::Assistant("SYNC TEST an answer.\n\n".repeat(60)), cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text(&lines(20), cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    let ev = |e: ClaudeEvent, cx: &mut VisualTestContext| {
        tx.send_blocking(RunEvent::Claude(e)).unwrap();
        cx.run_until_parked();
        cx.executor().advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        next_frame(cx);
    };
    ev(ClaudeEvent::ToolUse("mcp__learning-skills-app__search".into()), cx);
    let sent = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::User(_))).unwrap());
    let places = |cx: &mut VisualTestContext| {
        let bubble = ws.read_with(cx, |ws, _| ws.sent.bubble(sent).get().unwrap());
        (bubble, cx.debug_bounds("agent-working").expect("the pill").top())
    };
    let at_first = places(cx);
    let room = cx.debug_bounds("agent-scroll").unwrap();
    assert_eq!(f32::from(at_first.0.top() - room.top()), 14., "at the top");
    assert!(at(format!("agent-prompt-more-{sent}"), cx).is_some(), "folded");
    assert!(at_first.1 >= at_first.0.bottom(), "the pill under it");
    ev(ClaudeEvent::MessageStart, cx);
    let mut pill = at_first.1;
    for _ in 0..40 {
        ev(ClaudeEvent::Delta("SYNC TEST a line of the answer.\n\n".into()), cx);
        let now = places(cx);
        assert_eq!(now.0, at_first.0, "the message is held");
        assert!(now.1 >= pill, "down with the text");
        pill = now.1;
        next_frame(cx);
        let in_view = cx.debug_bounds("agent-working").unwrap().center().y <= cx.debug_bounds("agent-scroll").unwrap().bottom();
        assert_eq!(cx.debug_bounds("agent-activity").is_none(), in_view, "said once");
    }
    assert!(pill > room.bottom(), "past the bottom");
    assert!(cx.debug_bounds("agent-to-bottom").is_some(), "the answer goes on below");
}

/// Text in the rows shown is selected as before.
#[gpui::test]
fn the_rows_shown_can_be_selected(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-select");
    let (ws, cx) = open(cx);
    say(&ws, Line::User(lines(20)), cx);
    let text = at("agent-message-0".into(), cx).unwrap();
    let row = |n: f32| text.top() + px(crate::editor::render::plain_margin() + 22. * n + 11.);
    let (from, to) = (point(text.left(), row(0.)), point(text.right(), row(1.)));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    next_frame(cx);
    let selected = ws.read_with(cx, |ws, cx| ws.reply_views[&0].editor.read(cx).core.sel.is_some_and(|s| !s.is_collapsed()));
    assert!(selected);
}

/// The first message is 14 under the header, and nothing scrolls by it; a
/// one-line message is as tall as the same question waiting.
#[gpui::test]
fn the_first_message_has_room_above(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("prompt-first");
    let (ws, cx) = open(cx);
    let (_tx, rx) = async_channel::unbounded::<crate::chat::RunEvent>();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text("SYNC TEST a question", cx);
        ws.send_agent_message(window, cx);
    });
    next_frame(cx);
    let place = |cx: &mut VisualTestContext| {
        let room = cx.debug_bounds("agent-scroll").unwrap();
        let bubble = ws.read_with(cx, |ws, _| ws.sent.bubble(0).get().unwrap());
        (f32::from(bubble.top() - room.top()), bubble.size)
    };
    let (top, sent) = place(cx);
    assert_eq!(top, 14.);
    assert_eq!(ws.read_with(cx, |ws, _| ws.agent_scroll.max_offset().y), px(0.), "nothing to scroll");
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("SYNC TEST a question", cx);
        ws.send_agent_message(window, cx);
    });
    next_frame(cx);
    let waiting = at("waiting-0".into(), cx).expect("it waits");
    assert_eq!((f32::from(sent.height), f32::from(waiting.size.height)), (42., 42.));
    assert!((sent.width - waiting.size.width).abs() <= px(1.), "{sent:?} {waiting:?}");
    // Another turn after it: still 14.
    say(&ws, Line::Assistant("SYNC TEST an answer".into()), cx);
    say(&ws, Line::User("SYNC TEST the next".into()), cx);
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    next_frame(cx);
    assert_eq!(place(cx).0, 14.);
}
