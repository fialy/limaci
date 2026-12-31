//! Live with OpenRouter: when what's said goes, the session's price limit,
//! and nobody there. No microphone, no OpenRouter: words are heard by hand,
//! and each turn is a stand-in's (`Chat::fake_openrouter`).

use super::*;
use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::openrouter::{Event, Spent};
use crate::persistence::{TestDir, write_meta};
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_speech::Transcript;
use std::time::{Duration, Instant};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// What's said is what OpenRouter reported, to a hundredth of a cent: a
/// step under way isn't in it, and one whose price never came is said
/// apart. The limit still counts both at their most.
#[test]
fn what_is_said_is_what_it_cost() {
    let p = Purse::new(0.50);
    assert_eq!(p.so_far(), "This Live session has cost nothing so far. It stops at 50 cents.");
    let (room, held) = p.hold(0.01, 0.00001, 2_000).unwrap();
    assert_eq!(room, 2_000);
    assert_eq!(p.cost(), (0., 0.), "not a step under way");
    held.paid(0.0113);
    assert_eq!(p.cost(), (0.0113, 0.));
    assert_eq!(p.so_far(), "This Live session has cost $0.0113 so far. It stops at 50 cents.", "not 2 cents");
    assert_eq!(p.end_words().unwrap(), "This Live session cost $0.0113.");
    // Stopped, or cut off: its price never came.
    drop(p.hold(0.01, 0.00001, 2_000).unwrap());
    assert!(close(p.cost().0, 0.0113) && close(p.cost().1, 0.03));
    assert_eq!(p.end_words().unwrap(), "This Live session cost between $0.0113 and $0.0413.");
    // Ended in the middle of a step: that one may be paid for too.
    let under_way = p.hold(0.02, 0., 1).unwrap();
    assert_eq!(p.end_words().unwrap(), "This Live session cost between $0.0113 and $0.0613.");
    under_way.1.paid(0.);
    // It still counts toward the limit.
    assert!(p.hold(0.46, 0.00001, 2_000).is_none() && p.over());
}

/// Under the field only close to the limit.
#[test]
fn the_limit_is_named_only_when_its_near() {
    let p = Purse::new(0.50);
    p.hold(0.39, 0., 1).unwrap().1.paid(0.39);
    assert_eq!(p.near_limit(), None);
    p.hold(0.02, 0., 1).unwrap().1.paid(0.02);
    assert_eq!(p.near_limit().unwrap(), "Live stops soon, at 50 cents");
}

#[test]
fn a_step_that_doesnt_fit_isnt_asked() {
    let p = Purse::new(0.10);
    let (_, first) = p.hold(0.02, 0.00001, 3_000).unwrap();
    // While the first is under way, only what's left of it counts.
    let (room, second) = p.hold(0.02, 0.00001, 65_536).unwrap();
    assert!((2_999..=3_000).contains(&room), "{room}: less room, not none");
    assert!(!p.over());
    assert!(p.hold(0.001, 0.00001, 65_536).is_none(), "nothing is left");
    assert!(p.over());
    first.paid(0.01);
    second.paid(0.01);
    assert!(p.over(), "Live is over, though some is left");
    assert!(p.over_words().contains("your limit of 10 cents") && p.over_words().contains("It has cost $0.0200."), "{}", p.over_words());
    // A price that isn't a number, or money back, counts as the most.
    let p = Purse::new(1.);
    p.hold(0.02, 0., 10).unwrap().1.paid(f64::NAN);
    p.hold(0.02, 0., 10).unwrap().1.paid(-5.);
    assert!(close(p.cost().1, 0.04) && p.cost().0 == 0.);
}

#[test]
fn money_is_in_plain_words() {
    for (d, words) in [(0.0004, "less than 1 cent"), (0.01, "1 cent"), (0.011, "2 cents"), (0.5, "50 cents"), (1., "$1"), (1.204, "$1.21"), (2., "$2")] {
        assert_eq!(money(d), words, "{d}");
    }
}

#[test]
fn what_sends_is_its_own_setting() {
    use Pause::*;
    assert_eq!(Sends::from_meta(None, Secs2), Sends::EachPause);
    assert_eq!(Sends::from_meta(None, OnlyOnSend), Sends::ByHand, "by hand with the others: with this one too");
    for (s, _, _) in SENDS {
        assert_eq!(Sends::from_meta(Some(s.to_meta()), OnlyOnSend), *s);
    }
    assert_eq!((Sends::Done.pause(Secs3), Sends::EachPause.pause(Secs3), Sends::EachPause.pause(OnlyOnSend), Sends::ByHand.pause(Secs3)), (WhenDone, Secs3, Secs2, OnlyOnSend));
    assert_eq!((limit_from_meta(None), limit_from_meta(Some("25")), limit_from_meta(Some("0")), limit_from_meta(Some("99999"))), (50, 25, 50, 50));
    let _dir = TestDir::new("live-paid-pause");
    write_meta(crate::live_pause::PAUSE_KEY, "3");
    assert_eq!((pause_with(Provider::OpenRouter), pause_with(Provider::Ollama)), (Secs3, Secs3));
}

/// A recognizer that failed: the next one still knows a loud room's quiet.
#[test]
fn a_loud_room_is_still_known_after_an_error() {
    let t0 = Instant::now();
    let at = |s: f32| t0 + Duration::from_secs_f32(s);
    let mut u = crate::live_pause::Utterance::default();
    for i in 0..30 {
        u.tick(at(i as f32 / 10.), Some(-38.), WHEN);
    }
    let mut u = u.only_room().goes_on(at(3.), "SYNC TEST one");
    let end = (30..100).find(|i| u.tick(at(*i as f32 / 10.), Some(-38.), WHEN) == crate::live_pause::Decision::End);
    assert!(end.is_some_and(|i| (79..=82).contains(&i)), "{end:?}");
}

const WHEN: Pause = Pause::WhenDone;

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

/// Live on with OpenRouter and `pause`, a recognizer's generation current.
fn live(ws: &Entity<Workspace>, pause: Pause, cx: &mut VisualTestContext) -> u64 {
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::OpenRouter;
            c.live_purse.get_or_insert_with(|| Purse::new(0.50));
        });
        ws.agent_open = true;
        ws.live_on = true;
        ws.live_pause = pause;
        ws.live_gen += 1;
        cx.notify();
        ws.live_gen
    })
}

/// Ticks every 100 ms from `from` to `to` seconds after `t0`: talking, or
/// quiet.
fn ticks(ws: &Entity<Workspace>, t0: Instant, from: f32, to: f32, talking: bool, cx: &mut VisualTestContext) {
    for i in 0..((to - from) * 10.).round() as usize {
        let at = t0 + Duration::from_secs_f32(from + i as f32 / 10.);
        ws.update(cx, |ws, cx| ws.live_tick(at, Some(if talking { -20. } else { -60. }), cx));
    }
    cx.run_until_parked();
}

fn hear(ws: &Entity<Workspace>, generation: u64, text: &str, is_final: bool, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.live_heard(generation, Transcript { text: text.into(), is_final }, cx));
    cx.run_until_parked();
}

fn asked(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::User(t) = l { Some(t.clone()) } else { None }).collect())
}

fn field(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_text(cx))
}

/// The next turn's stand-in: it answers when it's told to.
fn next(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> async_channel::Sender<Event> {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_openrouter.push_back(rx)));
    tx
}

fn answers(tx: &async_channel::Sender<Event>, cx: &mut VisualTestContext) {
    tx.send_blocking(Event::Text("Fine.".into())).unwrap();
    tx.send_blocking(Event::Done(Spent::default())).unwrap();
    cx.run_until_parked();
}

/// He pauses in a thought: nothing goes. Done: all of it goes, once, paid
/// from the session.
#[gpui::test]
fn everything_goes_once_when_hes_done(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-done");
    let (ws, cx) = open(cx);
    let _tx = next(&ws, cx);
    let g = live(&ws, Pause::WhenDone, cx);
    let t0 = Instant::now();
    hear(&ws, g, "SYNC TEST add that", false, cx);
    ticks(&ws, t0, 0., 4.5, false, cx);
    hear(&ws, g, "SYNC TEST add that in two short sentences and send", false, cx);
    ticks(&ws, t0, 4.5, 6., true, cx);
    ticks(&ws, t0, 6., 10.9, false, cx);
    assert!(asked(&ws, cx).is_empty(), "4.9 s of quiet, and \u{201C}send\u{201D} is a word like any other");
    ticks(&ws, t0, 10.9, 11.3, false, cx);
    assert_eq!(asked(&ws, cx), ["SYNC TEST add that in two short sentences and send"]);
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert_eq!(c.openrouter_sent.len(), 1);
        assert!(std::sync::Arc::ptr_eq(c.openrouter_purses[0].as_ref().unwrap(), c.live_purse.as_ref().unwrap()));
    });
}

/// The recognizer ends by itself (its minute is over): the words stay, and
/// the quiet after them still sends them.
#[gpui::test]
fn a_recognizers_own_end_doesnt_send_nor_forget(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-cap");
    let (ws, cx) = open(cx);
    let _tx = next(&ws, cx);
    let g = live(&ws, Pause::WhenDone, cx);
    hear(&ws, g, "SYNC TEST one", false, cx);
    hear(&ws, g, "SYNC TEST one", true, cx);
    assert!(asked(&ws, cx).is_empty());
    assert_eq!(field(&ws, cx), "SYNC TEST one");
    // (No recognizer starts in tests, which ends Live: on again as it was.)
    let g = live(&ws, Pause::WhenDone, cx);
    hear(&ws, g, "and two", false, cx);
    let t0 = Instant::now();
    ticks(&ws, t0, 0., 5.3, false, cx);
    assert_eq!(asked(&ws, cx), ["SYNC TEST one and two"]);
}

/// Words that wait for an answer, more said after them, and a recognizer
/// that ends by itself in between: he changed nothing, so all of it goes.
#[gpui::test]
fn waiting_words_and_a_new_recognizer_still_go(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-waiting-cap");
    let (ws, cx) = open(cx);
    let first = next(&ws, cx);
    let _second = next(&ws, cx);
    live(&ws, Pause::WhenDone, cx);
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance("SYNC TEST one".into(), cx));
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance("two".into(), cx));
    let again = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, _| {
            ws.live_on = true;
            ws.live_gen += 1;
            ws.live_gen
        })
    };
    // What a recognizer's own end leaves, without starting the next one
    // (none starts in tests, and that would end Live).
    let g = again(&ws, cx);
    hear(&ws, g, "three", false, cx);
    ws.update(cx, |ws, _| ws.live_said.1.end(ws.live_said.0));
    let g = again(&ws, cx);
    hear(&ws, g, "four", false, cx);
    assert_eq!(field(&ws, cx), "two three four");
    answers(&first, cx);
    ticks(&ws, Instant::now(), 0., 5.3, false, cx);
    assert_eq!(asked(&ws, cx), ["SYNC TEST one", "two three four"]);
}

/// Changed in the field, they wait for Send.
#[gpui::test]
fn words_he_changed_wait_for_send(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-changed");
    let (ws, cx) = open(cx);
    let _tx = next(&ws, cx);
    let g = live(&ws, Pause::WhenDone, cx);
    hear(&ws, g, "SYNC TEST what is a rover", false, cx);
    ws.update(cx, |ws, cx| ws.set_agent_text("SYNC TEST what is a river", cx));
    ticks(&ws, Instant::now(), 0., 20., false, cx);
    assert!(asked(&ws, cx).is_empty());
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx), ["SYNC TEST what is a river"]);
}

/// Said during an answer: it waits for it, and the answer is never stopped.
#[gpui::test]
fn an_answer_thats_paid_for_is_never_stopped(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-waits");
    let (ws, cx) = open(cx);
    let first = next(&ws, cx);
    let _second = next(&ws, cx);
    live(&ws, Pause::Secs2, cx);
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance("SYNC TEST one".into(), cx));
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance("SYNC TEST two".into(), cx));
    cx.run_until_parked();
    assert_eq!((asked(&ws, cx), field(&ws, cx).as_str()), (vec!["SYNC TEST one".to_string()], "SYNC TEST two"));
    assert!(!first.is_closed(), "it goes on answering");
    answers(&first, cx);
    cx.executor().advance_clock(crate::app::LIVE_DUE_AFTER * 2);
    cx.run_until_parked();
    assert_eq!((asked(&ws, cx), field(&ws, cx).as_str()), (vec!["SYNC TEST one".to_string(), "SYNC TEST two".into()], ""));
}

/// A step that doesn't fit ends Live, once the chat has said so; and what
/// the session cost is shown while it runs.
#[gpui::test]
fn the_limit_turns_live_off(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-limit");
    let (ws, cx) = open(cx);
    let tx = next(&ws, cx);
    live(&ws, Pause::Secs2, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("live-cost").is_none() && cx.debug_bounds("ai-usage").is_some(), "behind the quiet button");
    assert_eq!(crate::ai_first::UNDER.with(|u| u.borrow().clone()), "AI answers can be wrong", "one calm line");
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance("SYNC TEST one".into(), cx));
    let purse = ws.read_with(cx, |ws, cx| ws.chat.read(cx).live_purse.clone().unwrap());
    purse.hold(0.45, 0., 1).unwrap().1.paid(0.45);
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(crate::ai_first::UNDER.with(|u| u.borrow().clone()), "AI answers can be wrong \u{b7} Live stops soon, at 50 cents");
    assert!(purse.hold(0.10, 0., 1).is_none());
    ticks(&ws, Instant::now(), 0., 0.3, false, cx);
    assert!(ws.read_with(cx, |ws, _| ws.live_on), "not before the turn has ended");
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance("SYNC TEST two".into(), cx));
    assert_eq!((asked(&ws, cx).len(), field(&ws, cx).as_str()), (1, "SYNC TEST two"), "nothing more goes");
    tx.send_blocking(Event::Error(NOT_ANSWERED.into())).unwrap();
    tx.send_blocking(Event::Done(Spent::default())).unwrap();
    cx.run_until_parked();
    ticks(&ws, Instant::now(), 0., 0.3, false, cx);
    assert!(cx.debug_bounds("live-cost").is_none());
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert!(!ws.live_on && c.live_purse.is_none());
        let said: Vec<_> = c.agent_log.iter().filter(|l| matches!(l, Line::System(_))).collect();
        assert!(matches!(&said[..], [Line::System(t)] if *t == purse.over_words()), "said once: {said:?}");
    });
}

/// Nobody touches the Mac: the next message waits, said once, and goes with
/// Send.
#[gpui::test]
fn with_nobody_there_it_waits(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-nobody");
    let (ws, cx) = open(cx);
    live(&ws, Pause::Secs2, cx);
    let said = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter(|l| matches!(l, Line::System(t) if t == STILL_THERE)).count());
    for i in 0..UNATTENDED {
        let tx = next(&ws, cx);
        ws.update(cx, |ws, cx| ws.dispatch_live_utterance(format!("SYNC TEST {i}"), cx));
        answers(&tx, cx);
    }
    assert_eq!((asked(&ws, cx).len(), said(&ws, cx)), (10, 0));
    for words in ["SYNC TEST the television", "SYNC TEST the television goes on"] {
        ws.update(cx, |ws, cx| ws.dispatch_live_utterance(words.into(), cx));
        assert_eq!((asked(&ws, cx).len(), said(&ws, cx), field(&ws, cx).as_str()), (10, 1, words));
    }
    let _tx = next(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx).last().map(String::as_str), Some("SYNC TEST the television goes on"));
}

/// A typed question isn't the Live session's: it has its own limit.
#[gpui::test]
fn a_typed_question_isnt_the_sessions(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-typed");
    let (ws, cx) = open(cx);
    let _tx = next(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.provider = Provider::OpenRouter);
        ws.set_agent_text("SYNC TEST typed", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert!(matches!(&ws.read_with(cx, |ws, cx| ws.chat.read(cx).openrouter_purses.clone())[..], [None]));
}

/// Live in a second window goes on with the same session: one limit, until
/// the last of them is off.
#[gpui::test]
fn two_windows_share_one_limit(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-windows");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    live(&ws, Pause::WhenDone, cx);
    let purse = ws.read_with(cx, |ws, cx| ws.chat.read(cx).live_purse.clone().unwrap());
    let (other, ocx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    ocx.run_until_parked();
    // (No recognizer starts in tests: it's on for a moment, then off.)
    other.update_in(ocx, |ws, window, cx| ws.toggle_live(window, cx));
    ocx.run_until_parked();
    let now = ws.read_with(cx, |ws, cx| ws.chat.read(cx).live_purse.clone());
    assert!(now.is_some_and(|p| std::sync::Arc::ptr_eq(&p, &purse)));
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).live_purse.is_none()));
}

/// Over the limit with Live on in two windows: off in both, said once.
#[gpui::test]
fn over_the_limit_is_said_once_with_two_windows(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-windows-over");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let (other, ocx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    ocx.run_until_parked();
    live(&ws, Pause::WhenDone, cx);
    live(&other, Pause::WhenDone, ocx);
    let purse = ws.read_with(cx, |ws, cx| ws.chat.read(cx).live_purse.clone().unwrap());
    assert!(purse.hold(9., 0., 1).is_none());
    for w in [&ws, &other] {
        w.update(cx, |ws, cx| ws.live_tick(Instant::now(), None, cx));
        cx.run_until_parked();
    }
    assert!(!ws.read_with(cx, |ws, _| ws.live_on) && !other.read_with(cx, |ws, _| ws.live_on));
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert!(c.live_purse.is_none());
        assert_eq!(c.agent_log.iter().filter(|l| matches!(l, Line::System(t) if *t == purse.over_words())).count(), 1);
    });
}

/// One window ends Live in the other in the middle of its own update: what
/// it cost is said, once.
#[gpui::test]
fn ended_from_another_window_says_what_it_cost(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("live-paid-windows-end");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let (other, ocx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    ocx.run_until_parked();
    live(&other, Pause::WhenDone, ocx);
    let purse = ws.read_with(cx, |ws, cx| ws.chat.read(cx).live_purse.clone().unwrap());
    purse.hold(0.03, 0., 1).unwrap().1.paid(0.03);
    ws.update(cx, |ws, cx| ws.stop_ai(cx));
    cx.run_until_parked();
    assert!(!other.read_with(cx, |ws, _| ws.live_on));
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert!(c.live_purse.is_none());
        assert_eq!(c.agent_log.iter().filter(|l| matches!(l, Line::System(t) if t == "This Live session cost $0.0300.")).count(), 1);
    });
}
