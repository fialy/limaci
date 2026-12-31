//! The line under an answer: hidden while you read, there when it's
//! wanted, and never moving the text.

use super::*;
use crate::agent_panel::Line;
use core::prelude::v1::test;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

#[test]
fn a_line_fades_from_where_it_is() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let q = Quiet::default();
    assert_eq!(q.seen(3, false, t0, false), (0., false), "one not seen before is hidden at once");
    assert_eq!(q.seen(3, true, t0, false), (0., true));
    let (half, going) = q.seen(3, true, ms(60), false);
    assert!(going && half > 0. && half < 1.);
    assert_eq!(q.seen(3, false, ms(60), false), (half, true), "back from where it was");
    assert_eq!(q.seen(3, false, ms(60 + 250), false), (0., false));
    q.seen(3, true, ms(400), false);
    assert_eq!(q.seen(3, true, ms(550), false), (1., false), "in after 150 ms");
    assert_eq!(q.seen(3, false, ms(600), true), (0., false), "Reduce Motion: at once");
}

fn at(id: String, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(id.into_boxed_str()))
}

fn wait(ms: u64, cx: &mut VisualTestContext) {
    for _ in 0..ms.div_ceil(50) {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        cx.run_until_parked();
    }
}

/// Answer `i`'s line can't be seen.
fn hidden(i: usize, cx: &mut VisualTestContext) -> bool {
    assert!(at(format!("agent-copy-{i}"), cx).is_some(), "{i}: its room is there");
    at(format!("agent-line-hidden-{i}"), cx).is_some()
}

/// Two turns: one with two steps that worked (its answer is line 3), one
/// without any (line 5).
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    let step = |t: &str| crate::live_steps::stored_line(t, None);
    let log = vec![Line::User("SYNC TEST q".into()), step("search"), step("read_note"), Line::Assistant("SYNC TEST one.".into()), Line::User("SYNC TEST r".into()), Line::Assistant("SYNC TEST two.".into())];
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        ws.chat.update(cx, |c, cx| {
            c.show_chat(Some(1), log, None);
            cx.notify();
        });
        cx.notify();
    });
    wait(500, cx);
    // (Its last message is at the top: the first answer is above.)
    ws.update(cx, |ws, cx| {
        ws.agent_follow = false;
        ws.sent.held.set(false);
        ws.agent_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    wait(100, cx);
    (ws, cx)
}

fn point_at(id: &str, cx: &mut VisualTestContext) {
    let b = at(id.into(), cx).unwrap_or_else(|| panic!("{id} isn't drawn"));
    cx.simulate_mouse_move(b.center(), None, Modifiers::none());
    wait(300, cx);
}

#[gpui::test]
fn it_hides_while_you_read_and_comes_back(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("quiet-line");
    let (ws, cx) = open(cx);
    assert!(hidden(3, cx) && hidden(5, cx), "under every answer, the last too");
    let places = |cx: &mut VisualTestContext| ["agent-reply-3", "agent-copy-3", "agent-pill-1", "agent-message-4", "agent-reply-5", "agent-copy-5"].map(|id| at(id.into(), cx).expect(id));
    let was = places(cx);
    point_at("agent-reply-3", cx);
    assert!(!hidden(3, cx) && hidden(5, cx), "on the answer: its own line");
    assert_eq!(places(cx), was, "nothing moves");
    cx.simulate_keystrokes("shift");
    cx.simulate_keystrokes("cmd-c");
    wait(400, cx);
    assert!(!hidden(3, cx), "a key pressed: the pointer is still there");
    point_at("agent-copy-5", cx);
    assert!(hidden(3, cx) && !hidden(5, cx), "on the line");
    point_at("agent-message-4", cx);
    assert!(hidden(3, cx) && hidden(5, cx), "on neither");
    // Its list open: it stays. Its check too.
    point_at("agent-copy-3", cx);
    let b = at("agent-pill-1".into(), cx).unwrap();
    cx.simulate_click(b.center(), Modifiers::none());
    wait(200, cx);
    point_at("agent-message-4", cx);
    assert!(!hidden(3, cx), "its list is open");
    ws.update(cx, |ws, cx| {
        ws.copied_reply = Some(5);
        cx.notify();
    });
    wait(300, cx);
    assert!(!hidden(5, cx), "the check after Copy");
}

/// An answer that comes under a still pointer waits; the pointer moving
/// counts at once.
#[gpui::test]
fn passing_under_the_pointer_isnt_pointing(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("quiet-line-pass");
    let (ws, cx) = open(cx);
    let on = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.step_pill.quiet.pointed.get());
    let frame = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    };
    point_at("agent-message-4", cx);
    let p = at("agent-reply-3".into(), cx).unwrap().center();
    assert_eq!(on(&ws, cx), None);
    cx.simulate_mouse_move(p, None, Modifiers::none());
    assert_eq!(on(&ws, cx), Some(3), "moved there: at once");
    ws.update(cx, |ws, cx| {
        ws.step_pill.quiet.pointed.set(None);
        cx.notify();
    });
    frame(cx);
    assert_eq!(on(&ws, cx), None, "found there: not yet");
    cx.executor().advance_clock(Duration::from_millis(200));
    frame(cx);
    assert_eq!(on(&ws, cx), None);
    cx.executor().advance_clock(Duration::from_millis(150));
    frame(cx);
    assert_eq!(on(&ws, cx), Some(3), "after 300 ms");
}

/// Tab reaches the line and shows it; Enter opens the list.
#[gpui::test]
fn tab_shows_it_and_enter_opens_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("quiet-line-tab");
    let (ws, cx) = open(cx);
    let focus = ws.read_with(cx, |ws, _| ws.edit_fold_focus.borrow().get(&1).cloned()).expect("its focus, hidden too");
    for _ in 0..40 {
        if cx.update(|window, _| focus.is_focused(window)) {
            break;
        }
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
    }
    assert!(cx.update(|window, _| focus.is_focused(window)), "Tab reaches it");
    wait(300, cx);
    assert!(!hidden(3, cx));
    cx.simulate_keystrokes("enter");
    wait(300, cx);
    assert!(at("agent-pill-steps-1".into(), cx).is_some(), "the list");
}

fn turn(tool: &str, change: impl Fn(&mut crate::live_steps::Shown)) -> Turn {
    let line = crate::live_steps::stored_line(tool, None);
    let mut s = crate::live_steps::shown(&[line], &Default::default(), 0);
    change(&mut s);
    Turn::of_steps(vec![s])
}

#[test]
fn what_it_stays_for() {
    let fine = || turn("search", |_| {});
    assert!(!stays(&fine(), false));
    assert!(stays(&fine(), true), "its list open");
    let but = |change: fn(&mut Turn)| {
        let mut t = fine();
        change(&mut t);
        t
    };
    assert!(stays(&but(|t| t.running = true), false));
    assert!(stays(&but(|t| t.stopped = true), false));
    assert!(stays(&turn("search", |s| s.missed = true), false), "a step that didn't work");
    assert!(stays(&turn("search", |s| s.failed = true), false));
    assert!(stays(&turn("write_note", |_| {}), false), "a note changed, undone or not");
    let only_copy = but(|t| {
        t.steps.clear();
        t.stopped = true;
    });
    assert!(!stays(&only_copy, false));
}
