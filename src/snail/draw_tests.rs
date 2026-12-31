//! The snail in the window: when it comes, where it stands, what takes its
//! place and what it asks for.

use super::super::moves::Arrival;
use super::super::{LAST, tests::set_on};
use super::*;
use crate::chat::RunEvent;
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};

/// With the snail until dropped.
struct On;

impl On {
    fn new() -> On {
        TRACKS.take();
        LAST.set(None);
        WAITS.set(0);
        set_on(true);
        On
    }
}

impl Drop for On {
    fn drop(&mut self) {
        TRACKS.take();
        LAST.set(None);
        set_on(false);
    }
}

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

/// `secs` go by, drawn on the way.
fn pass(secs: f32, cx: &mut VisualTestContext) {
    for _ in 0..(secs * 20.).round() as u32 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn shown() -> bool {
    TRACKS.with_borrow(|t| t.values().any(|t| t.shown))
}

/// How it stands now.
fn stands(cx: &mut VisualTestContext) -> Pose {
    let now = cx.executor().now();
    TRACKS.with_borrow(|t| {
        let t = t.values().next().expect("the snail");
        t.snail.pose(now.saturating_duration_since(t.zero).as_secs_f64())
    })
}

fn panel(open: bool, ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.agent_open = open;
        cx.notify();
    });
    cx.run_until_parked();
}

/// It comes when the panel opens: Peek the first time, another way the
/// next, and what came last is known after a restart.
#[gpui::test]
#[ignore = "the AI panel has no snail since 2026-12-29"]
fn it_comes_when_the_panel_opens(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new_library("snail-comes");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let _on = On::new();
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = open(cx);
    assert!(cx.debug_bounds("snail").is_some());
    assert_eq!(LAST.get(), Some(Arrival::Peek));
    pass(4., cx);
    assert_eq!((stands(cx).x, stands(cx).y), (110., 0.));
    for _ in 0..6 {
        let before = LAST.get();
        panel(false, &ws, cx);
        assert!(!shown());
        panel(true, &ws, cx);
        assert!(shown() && LAST.get() != before, "it comes again, another way");
    }
    let last = LAST.take();
    super::super::init();
    assert_eq!(LAST.get(), last, "kept");
}

/// With the snail in view the pill beside it has words only; hidden, the
/// pill has its rings again.
#[gpui::test]
#[ignore = "the AI panel has no snail since 2026-12-29"]
fn the_pill_has_a_mark_only_without_the_snail(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("snail-pill");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let _on = On::new();
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = open(cx);
    pass(4., cx);
    let (_tx, rx) = async_channel::unbounded::<RunEvent>();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| {
                c.provider = crate::app::Provider::Claude;
                c.fake_runs.push_back(rx);
            });
            ws.set_agent_text("hello", cx);
            ws.send_agent_message(window, cx);
        })
    });
    pass(2., cx);
    ws.read_with(cx, |ws, cx| assert!(ws.chat.read(cx).busy(), "a turn runs"));
    assert!(shown() && stands(cx).look.1 < -0.9, "it thinks: {:?}", stands(cx));
    assert!(cx.debug_bounds("agent-working-mark").is_none(), "words only");
    // However often it's drawn for something else, one frame is waited for.
    for _ in 0..5 {
        cx.executor().advance_clock(Duration::from_millis(3));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(WAITS.get() <= 1, "{} wait", WAITS.get());
    }
    // An answer that grows down to the box takes its place, the pill still
    // in view.
    let grown = (0..60).any(|_| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, cx| {
                c.agent_log.push(Line::Assistant("a line".into()));
                cx.notify();
            });
            cx.notify();
        });
        pass(0.2, cx);
        !shown()
    });
    pass(1.5, cx);
    assert!(grown && stands(cx).y == HIDDEN);
    assert!(cx.debug_bounds("agent-working-mark").is_some(), "the rings");
}

/// Its eyes go to the caret; and it stands on the box, however high.
#[gpui::test]
#[ignore = "the AI panel has no snail since 2026-12-29"]
fn it_looks_at_what_you_type(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("snail-type");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let _on = On::new();
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = open(cx);
    pass(6.5, cx);
    let low = cx.debug_bounds("snail").unwrap().top();
    ws.update(cx, |ws, cx| ws.set_agent_text("a\nb\nc\nlast", cx));
    pass(0.6, cx);
    let p = stands(cx);
    assert!(p.look.1 > 1. && p.look.0 < -0.5, "down, at the left: {:?}", p.look);
    assert!(cx.debug_bounds("snail").unwrap().top() < low - px(50.), "it went up with the box");
}

/// At rest: no frame and no timer.
#[gpui::test]
#[ignore = "the AI panel has no snail since 2026-12-29"]
fn at_rest_nothing_is_asked_for(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("snail-rest");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let _on = On::new();
    if motion::system_reduced() {
        return;
    }
    let (_ws, cx) = open(cx);
    pass(29., cx);
    let before = ASKED.get();
    assert!(before.0 > 0 && stands(cx).body < 0.3, "in its shell");
    pass(10., cx);
    assert_eq!(ASKED.get(), before);
}

/// The snail isn't in the AI panel (the owner, 2026-12-29): not when it
/// opens, not in a turn, not after it. The pill has its own mark all along.
#[gpui::test]
fn the_panel_has_no_snail(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("snail-none");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let _on = On::new();
    let (ws, cx) = open(cx);
    let none = |cx: &mut VisualTestContext, when: &str| {
        pass(2., cx);
        assert!(cx.debug_bounds("snail").is_none() && !shown() && LAST.get().is_none(), "{when}");
    };
    none(cx, "opened");
    let (tx, rx) = async_channel::unbounded::<RunEvent>();
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| {
                c.provider = crate::app::Provider::Claude;
                c.fake_runs.push_back(rx);
            });
            ws.set_agent_text("hello", cx);
            ws.send_agent_message(window, cx);
        })
    });
    none(cx, "a turn runs");
    assert!(cx.debug_bounds("agent-working-mark").is_some(), "the pill's own mark");
    tx.send_blocking(RunEvent::Done).unwrap();
    none(cx, "over");
}

/// Each window has its own: one closed panel leaves the other's alone.
#[gpui::test]
fn two_windows_have_a_snail_each(_: &mut TestAppContext) {
    let track = |shown| Track { snail: Snail::new(), zero: Instant::now(), due: None, frame: None, still: None, shown };
    let [one, two] = [1u64, 2].map(EntityId::from);
    TRACKS.set(HashMap::from([(one, track(true)), (two, track(false))]));
    assert!(super::shown(one) && !super::shown(two));
    away(one);
    assert!(!super::shown(one));
    assert!(TRACKS.take().contains_key(&two));
}

fn at(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

#[test]
fn what_takes_its_place() {
    let edge = 800.;
    let free = |room, end, row| place(edge, room, end, row, 1000.);
    assert_eq!(free(800., Some(300.), None), (false, MARGIN));
    assert_eq!(free(800., None, None), (false, MARGIN));
    assert!(!free(800., Some(748.), None).0 && free(800., Some(749.), None).0, "text within 52");
    assert!(free(776., Some(300.), None).0, "a line above the box");
    // The closed row: 8 beside its words; with a card under or over it, not.
    let row = (at(1013., 772., 296., 20.), at(1029., 772., 160., 20.));
    assert_eq!(free(772., Some(300.), Some(row)), (false, 197.));
    assert!(free(700., Some(300.), Some(row)).0, "and something above it");
    let lifted = (at(1013., 700., 296., 20.), at(1029., 700., 160., 20.));
    assert!(free(700., Some(300.), Some(lifted)).0, "something between");
}

#[test]
fn it_stands_as_on_the_page() {
    let p = Still::Ahead.pose();
    assert_eq!((p.all((5., 7.)), p.body((5., 7.))), ((5., 7.), (5., 7.)));
    // Wider and flatter round (12, 21), and higher.
    let q = Pose { squash: (-2., 2., 0.5), ..p }.all((13., 19.));
    assert_eq!(q, (14., 18.));
    let coil: Vec<_> = spiral().collect();
    assert!(coil.len() == 61 && (coil[0].0 - 9.3).abs() < 1e-9 && coil[0].1 == 13.);
}
