//! The thinking circles: each in its own place and at its own moment, still
//! under Reduce Motion, and next to nothing to draw.

use super::*;
use crate::agent_panel::Line;
use crate::app::{Provider, Workspace};
use core::prelude::v1::test;

/// What GPUI scales a circle to when its clock has run for `ran`.
pub(super) fn scale_at(period: Duration, ran: Duration) -> f32 {
    let far = (ran.as_secs_f64() % period.as_secs_f64() / period.as_secs_f64()) as f32;
    let there = 1. - (2. * far - 1.).abs();
    let eased = if there < 0.5 { 2. * there * there } else { 1. - (2. - 2. * there).powi(2) / 2. };
    1. + (SMALLEST - 1.) * eased
}

const fn secs(s: f64) -> Duration {
    Duration::from_nanos((s * 1e9) as u64)
}

/// How far circle `i` is from its moment, in seconds: drawn when the clock
/// had run for `drawn`, looked at when it has run for `ran`.
fn off(i: usize, began: Duration, drawn: Duration, ran: Duration) -> f64 {
    // (The mark's own round: the middle circle's, as it began.)
    let round = period(MIDDLE, began, began).as_secs_f64();
    let p = period(i, began, drawn).as_secs_f64();
    let is = ran.as_secs_f64() % p / p;
    let should = ((ran - began).as_secs_f64() / round + f64::from(CIRCLES[i].ahead / ROUND)).rem_euclid(1.);
    let d = (is - should).rem_euclid(1.);
    d.min(1. - d) * round
}

/// Each circle begins as far into its round as it should, whenever that is,
/// and a round takes 2.8 seconds.
#[test]
fn each_circle_begins_at_its_moment() {
    for began in [10., 61.3, 754.9, 5000.1, 400_000.] {
        for i in 0..CIRCLES.len() {
            let at = secs(began);
            assert!(off(i, at, at, at) < 0.002, "{began} {i}: {}", off(i, at, at, at));
            let p = period(i, at, at).as_secs_f32();
            assert!((p / ROUND - 1.).abs() < 3. / began as f32, "{began} {i}: {p}");
        }
    }
    // The app has only just started: still a round, if not yet its own.
    for i in 0..CIRCLES.len() {
        assert!(period(i, Duration::ZERO, Duration::ZERO).as_secs_f32() > 0.9, "{i}");
    }
}

/// Until the window is drawn again no circle is seen off its moment, and
/// that drawing puts it right.
#[test]
fn the_circles_stay_together() {
    for began in [45., 300., 7200.] {
        let (began, mut ran) = (secs(began), secs(began));
        for _ in 0..60 {
            let next = ran + ran.mul_f32(DRIFT / (0.4 * ROUND)).max(Duration::from_secs(2));
            for i in 0..CIRCLES.len() {
                assert!(off(i, began, ran, ran) < 0.002 && off(i, began, ran, next) < f64::from(DRIFT) + 0.01, "{began:?} {ran:?} {i}: {}", off(i, began, ran, next));
            }
            ran = next;
        }
    }
}

/// From whole to half its size and back, in its own place.
#[test]
fn a_circle_scales_from_its_own_middle() {
    let p = Duration::from_secs_f32(ROUND);
    assert_eq!([0., 1.4, 2.8].map(|s| scale_at(p, secs(s))), [1., SMALLEST, 1.]);
    assert!((scale_at(p, secs(0.7)) - 0.75).abs() < 0.001);
    for (i, c) in CIRCLES.iter().enumerate() {
        for s in [1., 0.8, SMALLEST] {
            let t = format!("{:?}", scaled(i, s));
            let from = t.find("translate: ").unwrap();
            let n: Vec<f32> = t[from..].split(|c: char| !(c.is_ascii_digit() || ".-e".contains(c))).filter_map(|n| n.parse().ok()).take(2).collect();
            let middle = |v: f32, by: f32| ((v - BOX / 2.) * s) * WIDE / BOX + by;
            let still = |v: f32| (v - BOX / 2.) * WIDE / BOX;
            assert!((middle(c.at.0, n[0]) - still(c.at.0)).abs() < 0.001 && (middle(c.at.1, n[1]) - still(c.at.1)).abs() < 0.001, "{i} at {s}: {t}");
        }
    }
}

/// Every circle can be drawn whole inside its box, and nothing else has
/// such a name.
#[test]
fn every_circle_is_there() {
    use gpui::AssetSource;
    let there = |f: &str| crate::design::icons::Assets.load(f).unwrap().is_some();
    assert!((0..5).all(|i| there(&format!("thinking/{i}.svg"))));
    assert!(!there("thinking/5.svg") && !there("thinking/x.svg"));
    for Circle { at: (x, y), r, .. } in CIRCLES {
        assert!([x - r, y - r].into_iter().all(|v| v >= -OVER) && [x + r, y + r].into_iter().all(|v| v <= BOX + OVER));
    }
}

/// Its one colour, whatever the accent.
#[test]
fn it_is_plum_with_every_accent() {
    let _look = crate::design::theme_tests::hold_look();
    let want = |v: u32| Hsla::from(rgb(v));
    let dark = crate::theme::dark();
    assert_eq!(color::plum(), want(if dark { 0xe19feb } else { 0x953ea3 }));
}

/// A chat of `long` questions and answers, and one more that's thought about.
fn thinking<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
    long: usize,
) -> (impl Sized + use<>, async_channel::Sender<crate::chat::RunEvent>, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = crate::persistence::held_test_dir(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::Claude;
            for i in 0..long {
                c.agent_log.push(Line::User(format!("SYNC TEST question {i}")));
                c.agent_log.push(Line::Assistant(format!("SYNC TEST answer {i}.")));
            }
            c.fake_runs.push_back(rx);
        });
        ws.set_agent_text("SYNC TEST", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    (dir, tx, ws, cx)
}

/// The window is drawn again for the circles, and goes on being: only
/// once in a while, and never under Reduce Motion.
#[gpui::test]
fn the_window_is_drawn_again_now_and_then(cx: &mut TestAppContext) {
    let (_dir, _tx, ws, cx) = thinking(cx, "thinking-again", 0);
    let count = |secs: u64, cx: &mut VisualTestContext| {
        let before = crate::app::RENDERS.with(|r| r.get());
        for _ in 0..secs * 10 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
        crate::app::RENDERS.with(|r| r.get()) - before
    };
    let first = count(60, cx);
    assert!((10..=32).contains(&first), "the first minute: {first}");
    count(1140, cx);
    let later = count(60, cx);
    assert!((1..=2).contains(&later), "after 20 minutes: {later}");
    cx.update(|_, cx| cx.set_reduce_motion(true));
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    count(60, cx);
    assert_eq!(count(120, cx), 0, "Reduce Motion");
    assert!(cx.debug_bounds("thinking-circles").is_some() && cx.debug_bounds("mark-moving").is_none());
}

/// A long wait in a long chat: how often the window is drawn for the mark,
/// and what one drawing takes.
#[gpui::test]
#[ignore = "measures"]
fn what_a_long_think_costs(cx: &mut TestAppContext) {
    let (_dir, _tx, _ws, cx) = thinking(cx, "thinking-cost", 300);
    let mut ran = 0;
    for (what, until) in [("the app's first minute", 60), ("up to 5 minutes", 300), ("up to 20 minutes", 1200)] {
        let before = crate::app::RENDERS.with(|r| r.get());
        let (mut spent, from) = (Duration::ZERO, ran);
        while ran < until * 10 {
            let n = crate::app::RENDERS.with(|r| r.get());
            let t = Instant::now();
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
            if crate::app::RENDERS.with(|r| r.get()) > n {
                spent += t.elapsed();
            }
            ran += 1;
        }
        assert!(cx.debug_bounds("mark-moving").is_some(), "it still thinks");
        let n = crate::app::RENDERS.with(|r| r.get()) - before;
        println!("{what}: {n} drawings in {} s, one takes {:?}", (ran - from) / 10, spent / (n as u32).max(1));
    }
}
