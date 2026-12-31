//! The sent message's way from behind the field to the top of the room.

use super::*;
use crate::agent_panel::ClaudeEvent;
use crate::chat::RunEvent;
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

/// `text` typed and drawn in the field, then sent.
fn send(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) -> async_channel::Sender<RunEvent> {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text(text, cx);
        cx.notify();
    });
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    tx
}

/// The next frame, `ms` later; how many were asked for.
fn frame(ms: u64, cx: &mut VisualTestContext) -> usize {
    cx.executor().advance_clock(Duration::from_millis(ms));
    let asked = cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    asked
}

fn next(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn card(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds("sent-lift")
}

fn close(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let near = |a: Pixels, b: Pixels| f32::from(a - b).abs() <= 1.;
    near(a.left(), b.left()) && near(a.top(), b.top()) && near(a.right(), b.right()) && near(a.bottom(), b.bottom())
}

fn guard() -> impl Drop {
    struct Both(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for Both {
        fn drop(&mut self) {}
    }
    let g = motion::FADES_HELD.lock().unwrap_or_else(|e| e.into_inner());
    motion::set_fades(true);
    Both(g)
}

#[test]
fn the_glide_is_the_css_curve() {
    assert_eq!((glide(0.), glide(1.)), (0., 1.));
    // cubic-bezier(.3, .7, .2, 1) at a quarter, half and three quarters.
    let all: Vec<f32> = (0..=20).map(|i| glide(i as f32 / 20.)).collect();
    assert!(all.windows(2).all(|w| w[0] <= w[1]), "never back: {all:?}");
    assert!(glide(0.25) > 0.5 && glide(0.5) > 0.85, "fast, then slow: {all:?}");
}

/// All of it is behind the box at first, a message taller than the box
/// too; then only what's above `UNDER` below the box's top shows.
#[test]
fn nothing_shows_under_the_box() {
    let to = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(180.)));
    let at = |top: f32| seen(to, px(top), px(800.));
    assert_eq!(at(816.).size.height, px(0.), "hidden");
    assert_eq!((at(700.).top(), at(700.).bottom()), (px(700.), px(816.)), "on its way out");
    for top in [816., 700., 50.] {
        assert_eq!((at(top).left(), at(top).right()), (to.left(), to.right()));
    }
    assert!(at(50.).bottom() >= to.bottom(), "all of it, there");
}

/// What's under the message comes after the older chat went, and as late
/// when there was none.
#[test]
fn the_new_turn_waits_in_an_empty_chat_too() {
    for old in [None, Some(px(-300.))] {
        let flight = Rc::new(Start { old }.to(0));
        let at = |t: Duration| Lift { flight: flight.clone(), text: String::new(), quotes: Vec::new(), t }.turn_seen();
        assert_eq!((at(Duration::ZERO), at(motion::pop())), (0., 0.), "{old:?}");
        assert_eq!(at(motion::pop() * 2), 1., "{old:?}");
    }
}

/// From behind the composer, as it is once emptied, straight up to the
/// bubble's place, in the bubble's size all the way, once; the field takes
/// keys meanwhile; then no more frames.
#[gpui::test]
fn it_rises_from_behind_the_field_once(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _g = guard();
    if motion::system_reduced() {
        return;
    }
    let _dir = crate::persistence::TestDir::new("lift-once");
    let (ws, cx) = open(cx);
    for text in ["SYNC TEST short", "SYNC TEST one\ntwo\nthree\nfour", &"SYNC TEST a long one that wraps. ".repeat(30)] {
        ws.update(cx, |ws, cx| ws.set_agent_text(text, cx));
        cx.run_until_parked();
        // As tall as its text.
        for _ in 0..3 {
            frame(100, cx);
        }
        let full = cx.debug_bounds("agent-composer").unwrap();
        let tx = send(&ws, text, cx);
        let first = card(cx).expect("on its way");
        let composer = cx.debug_bounds("agent-composer").unwrap();
        assert!(composer.top() >= full.top(), "the box is emptied");
        assert_eq!(text.contains("wraps") || text.contains('\n'), composer.top() > full.top(), "and lower, after more than a row");
        assert_eq!(f32::from(first.top() - composer.top()), UNDER, "behind the box as it is now");
        assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "", "the field is empty");
        let line = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::User(_))).unwrap());
        let to = ws.read_with(cx, |ws, _| ws.sent.bubble(line).get().unwrap());
        let room = cx.debug_bounds("agent-scroll").unwrap();
        assert_eq!(to.top(), room.top() + px(14.), "the bubble is at the top from the first frame");
        ws.update(cx, |ws, cx| ws.set_agent_text("typed on the way", cx));
        let mut top = first.top();
        for _ in 0..4 {
            assert!(frame(100, cx) > 0, "frames while it rises");
            let now = card(cx).expect("on its way");
            assert!(now.top() < top, "up");
            top = now.top();
            assert_eq!((now.left(), now.size), (to.left(), to.size), "only up");
            assert_eq!(ws.read_with(cx, |ws, _| ws.sent.bubble(line).get().unwrap()), to, "the bubble doesn't move");
        }
        frame(95, cx);
        assert!(close(card(cx).unwrap(), to), "{:?} at {to:?}", card(cx));
        frame(10, cx);
        assert!(card(cx).is_none() && ws.read_with(cx, |ws, _| ws.sent.flight.borrow().is_none()), "there");
        assert_eq!(ws.read_with(cx, |ws, _| ws.sent.bubble(line).get().unwrap()), to);
        assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "typed on the way");
        for _ in 0..3 {
            frame(200, cx);
        }
        assert_eq!(frame(200, cx), 0, "nothing asked for at rest");
        tx.send_blocking(RunEvent::Claude(ClaudeEvent::Result { text: "Done.".into(), is_error: false, session: None, resume_failed: false })).unwrap();
        cx.run_until_parked();
    }
}

/// The older chat is drawn where it was as it goes, then where it belongs.
#[gpui::test]
fn the_older_chat_goes_where_it_was(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _g = guard();
    if motion::system_reduced() {
        return;
    }
    let _dir = crate::persistence::TestDir::new("lift-old");
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, cx| {
        ws.chat_line(Line::User("SYNC TEST before".into()), cx);
        ws.chat_line(Line::Assistant("SYNC TEST a line of an answer.\n\n".repeat(60)), cx);
    });
    cx.run_until_parked();
    let was = cx.debug_bounds("agent-reply-1").unwrap();
    let _tx = send(&ws, "SYNC TEST next", cx);
    assert_eq!(cx.debug_bounds("agent-reply-1").unwrap().top(), was.top(), "where it was");
    frame(200, cx);
    let room = cx.debug_bounds("agent-scroll").unwrap();
    assert!(cx.debug_bounds("agent-reply-1").unwrap().bottom() <= room.top(), "above the room");
}

/// Everything that ends it at once, the bubble there.
#[gpui::test]
fn it_ends_cleanly(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _g = guard();
    if motion::system_reduced() {
        return;
    }
    let _dir = crate::persistence::TestDir::new("lift-ends");
    let (ws, cx) = open(cx);
    type End = fn(&Entity<Workspace>, &mut VisualTestContext);
    let ends: [(&str, End); 6] = [
        ("Stop", |ws, cx| ws.update(cx, |ws, cx| _ = ws.stop_ai(cx))),
        ("the panel closed", |ws, cx| {
            ws.update(cx, |ws, cx| {
                ws.agent_open = false;
                cx.notify();
            });
            cx.run_until_parked();
            ws.update(cx, |ws, cx| {
                ws.agent_open = true;
                cx.notify();
            });
        }),
        ("the panel's width", |ws, cx| {
            ws.update_in(cx, |ws, window, cx| {
                ws.set_agent_width(500., window, false);
                cx.notify();
            })
        }),
        ("a scroll", |_, cx| {
            let position = cx.debug_bounds("agent-scroll").unwrap().center();
            cx.simulate_event(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(0.), px(30.))), ..Default::default() });
        }),
        ("the window's size", |_, cx| cx.simulate_resize(size(px(1300.), px(800.)))),
        ("another chat", |ws, cx| {
            // The answer came at once: the lift goes on without the turn.
            ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| {
                c.agent_streaming = false;
                cx.notify();
            }));
            cx.run_until_parked();
            assert!(card(cx).is_some(), "the turn over, still in the air");
            ws.update(cx, |ws, cx| {
                ws.chat.update(cx, |c, cx| _ = c.new_chat(cx));
                cx.notify();
            })
        }),
    ];
    for (what, end) in ends {
        let _tx = send(&ws, "SYNC TEST a message", cx);
        frame(100, cx);
        assert!(card(cx).is_some(), "{what}: in the air");
        end(&ws, cx);
        cx.run_until_parked();
        assert!(card(cx).is_none(), "{what}: over");
        assert!(ws.read_with(cx, |ws, _| ws.sent.flight.borrow().is_none()), "{what}: over");
        ws.update(cx, |ws, cx| _ = ws.stop_ai(cx));
        cx.run_until_parked();
    }
    // Stopped, and sent again at once: the new one flies, the old is there.
    let _a = send(&ws, "SYNC TEST first", cx);
    frame(100, cx);
    ws.update(cx, |ws, cx| _ = ws.stop_ai(cx));
    let _b = send(&ws, "SYNC TEST second", cx);
    let line = ws.read_with(cx, |ws, _| ws.sent.flight.borrow().as_ref().unwrap().line);
    assert!(matches!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log[line].clone()), Line::User(t) if t == "SYNC TEST second"));
}

/// Nothing flies for a line from elsewhere, a refused send, a second
/// window, or under Reduce Motion.
#[gpui::test]
fn only_what_is_sent_from_this_field_flies(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _g = guard();
    let _dir = crate::persistence::TestDir::new("lift-only");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let none = |what: &str, ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        assert!(card(cx).is_none() && ws.read_with(cx, |ws, _| ws.sent.flight.borrow().is_none()), "{what}");
    };
    ws.update(cx, |ws, cx| ws.chat_line(Line::User("SYNC TEST from the iPhone".into()), cx));
    none("elsewhere", &ws, cx);
    let provider = ws.read_with(cx, |ws, cx| ws.chat.read(cx).provider);
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.provider = crate::app::Provider::Nobody);
        ws.set_agent_text("SYNC TEST refused", cx);
        ws.send_agent_message(window, cx);
        assert_eq!(ws.agent_text(cx), "SYNC TEST refused");
        ws.chat.update(cx, |c, _| c.provider = provider);
    });
    none("refused", &ws, cx);
    // Whatever "Fade menus and popovers" says.
    for fades in [true, false] {
        motion::set_fades(fades);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let _tx = send(&ws, "SYNC TEST under Reduce Motion", cx);
        none("Reduce Motion", &ws, cx);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        ws.update(cx, |ws, cx| _ = ws.stop_ai(cx));
    }
    motion::set_fades(true);
    ws.update(cx, |ws, cx| _ = ws.stop_ai(cx));
    // Two windows over the one chat: it flies in the one it's sent from.
    let (other, ocx) = second.add_window_view(Workspace::new_in);
    ocx.run_until_parked();
    let _tx = send(&ws, "SYNC TEST with another window", cx);
    if !motion::system_reduced() {
        assert!(ws.read_with(cx, |ws, _| ws.sent.flight.borrow().is_some()));
    }
    let there = other.read_with(ocx, |ws, cx| (ws.sent.flight.borrow().is_none(), ws.chat.read(cx).agent_log.len()));
    assert!(there.0 && there.1 > 1, "the same chat there, nothing in the air: {there:?}");
    ws.update(cx, |ws, _| ws.sent.land());
    next(cx);
    let line = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::User(_))).unwrap());
    let (bubble, room) = (ws.read_with(cx, |ws, _| ws.sent.bubble(line).get().unwrap()), cx.debug_bounds("agent-scroll").unwrap());
    assert_eq!(bubble.top(), room.top() + px(14.), "at its place at once");
}

/// "Fade menus and popovers" off is for menus: the message rises, all the
/// way.
#[gpui::test]
fn it_rises_with_the_menus_fades_off(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _g = guard();
    if motion::system_reduced() {
        return;
    }
    let _dir = crate::persistence::TestDir::new("lift-no-fades");
    // Off since the last run, as the app starts.
    crate::persistence::write_meta(motion::FADES_KEY, "0");
    let (ws, cx) = open(cx);
    assert!(motion::reduced(), "menus don't fade");
    assert!(!cx.update(|_, cx| motion::ai_panel_still(cx)));
    let _tx = send(&ws, "SYNC TEST with fades off", cx);
    let first = card(cx).expect("on its way");
    assert!(frame(100, cx) > 0, "frames while it rises");
    assert!(card(cx).expect("still on its way").top() < first.top(), "up");
    frame(500, cx);
    assert!(card(cx).is_none(), "there");
    motion::set_fades(true);
}
