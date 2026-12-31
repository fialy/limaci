//! Live's pause in the window: the watchdog's ticks (`live_tick`) with
//! the mic's level, the words as they're heard (`live_heard`), and Return.
//! Tests have no recognizer, so an ended utterance is sent at once (with
//! one, its final sends it: `end_live_utterance`).

use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::live_pause::Pause;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_speech::Transcript;
use std::time::{Duration, Instant};

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

fn users(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| {
        ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::User(t) = l { Some(t.clone()) } else { None }).collect()
    })
}

/// Live on with `pause`, a recognizer's generation current.
fn live(ws: &Entity<Workspace>, pause: Pause, cx: &mut VisualTestContext) -> u64 {
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = crate::app::Provider::Claude);
        ws.live_on = true;
        ws.live_pause = pause;
        ws.live_gen += 1;
        ws.live_gen
    })
}

/// Ticks every 100 ms from `from` to `to` seconds after `t0` at `level`;
/// `words` heard at the times given (seconds).
fn ticks(ws: &Entity<Workspace>, generation: u64, t0: Instant, from: f32, to: f32, level: Option<f32>, words: &[(f32, &str)], cx: &mut VisualTestContext) {
    let n = ((to - from) * 10.0).round() as usize;
    for i in 0..n {
        let at = from + i as f32 / 10.0;
        ws.update(cx, |ws, cx| {
            if let Some((_, w)) = words.iter().find(|(a, _)| (a - at).abs() < 0.05) {
                ws.live_heard(generation, Transcript { text: (*w).into(), is_final: false }, cx);
            }
            ws.live_tick(t0 + Duration::from_secs_f32(at), level, cx);
        });
    }
    cx.run_until_parked();
}

#[gpui::test]
fn talking_with_the_words_far_apart_isnt_sent(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("pause-talking");
    let (ws, cx) = open(cx);
    let g = live(&ws, Pause::Secs2, cx);
    let t0 = Instant::now();
    let words = [(1.5, "SYNC TEST so"), (3.0, "SYNC TEST so I"), (4.5, "SYNC TEST so I was"), (6.0, "SYNC TEST so I was thinking"), (7.5, "SYNC TEST so I was thinking about")];
    ticks(&ws, g, t0, 0.0, 9.0, Some(-20.0), &words, cx);
    assert!(users(&ws, cx).is_empty(), "{:?}", users(&ws, cx));
}

#[gpui::test]
fn quiet_for_the_pause_sends_it_once(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("pause-quiet");
    let (ws, cx) = open(cx);
    let g = live(&ws, Pause::Secs2, cx);
    let t0 = Instant::now();
    ticks(&ws, g, t0, 0.0, 3.0, Some(-20.0), &[(2.5, "SYNC TEST add a line")], cx);
    ticks(&ws, g, t0, 3.0, 4.8, Some(-60.0), &[], cx);
    assert!(users(&ws, cx).is_empty(), "not yet: 1.8 s of quiet");
    ticks(&ws, g, t0, 4.8, 5.2, Some(-60.0), &[], cx);
    assert_eq!(users(&ws, cx), ["SYNC TEST add a line"], "sent");
    // Still quiet, before the next recognizer starts: it isn't ended
    // again (which would retire whatever listens next).
    let after = ws.update(cx, |ws, _| {
        ws.live_on = true;
        ws.live_gen
    });
    ticks(&ws, after, t0, 5.2, 10.0, Some(-60.0), &[], cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.live_gen), after, "not ended again");
    assert_eq!(users(&ws, cx), ["SYNC TEST add a line"], "sent once");
}

#[gpui::test]
fn only_on_send_waits_through_any_pause_and_return_sends(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("pause-only-send");
    let (ws, cx) = open(cx);
    let g = live(&ws, Pause::OnlyOnSend, cx);
    let t0 = Instant::now();
    ticks(&ws, g, t0, 0.0, 3.0, Some(-20.0), &[(2.5, "SYNC TEST add a line")], cx);
    ticks(&ws, g, t0, 3.0, 30.0, Some(-60.0), &[], cx);
    assert!(users(&ws, cx).is_empty());
    // Return in the composer: it goes, the Live way (no turn of its own).
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    assert_eq!(users(&ws, cx), ["SYNC TEST add a line"]);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.is_empty()), "not a normal turn");
}

#[gpui::test]
fn a_spoken_send_then_quiet_sends_without_the_word(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("pause-spoken-send");
    let (ws, cx) = open(cx);
    let g = live(&ws, Pause::OnlyOnSend, cx);
    let t0 = Instant::now();
    ticks(&ws, g, t0, 0.0, 3.0, Some(-20.0), &[(2.9, "SYNC TEST add a line send")], cx);
    ticks(&ws, g, t0, 3.0, 4.0, Some(-60.0), &[], cx);
    assert_eq!(users(&ws, cx), ["SYNC TEST add a line"]);
}

fn heard(ws: &Entity<Workspace>, generation: u64, text: &str, is_final: bool, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.live_heard(generation, Transcript { text: text.into(), is_final }, cx));
    cx.run_until_parked();
}

fn field(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_text(cx))
}

fn type_in(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.set_agent_text(text, cx));
}

/// Live on as `live`, with a recognizer to come after this one.
fn again(ws: &Entity<Workspace>, pause: Pause, cx: &mut VisualTestContext) -> u64 {
    live(ws, pause, cx)
}

/// What he types or corrects stays while Live hears more: its words come
/// after it, and all of it goes together.
#[gpui::test]
fn words_typed_in_live_stay_and_go_with_what_is_heard(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("live-typed");
    let (ws, cx) = open(cx);
    // Typed before anything is heard.
    let g = live(&ws, Pause::Secs2, cx);
    type_in(&ws, "Please", cx);
    heard(&ws, g, "add a", false, cx);
    assert_eq!(field(&ws, cx), "Please add a");
    // Typed between two partials.
    type_in(&ws, "Please add a red", cx);
    heard(&ws, g, "add a line", false, cx);
    assert_eq!(field(&ws, cx), "Please add a red line");
    // A word heard is corrected, in the middle.
    type_in(&ws, "Please put a red line", cx);
    heard(&ws, g, "add a line under it", false, cx);
    assert_eq!(field(&ws, cx), "Please put a red line under it");
    heard(&ws, g, "add a line under it now", true, cx);
    assert_eq!(users(&ws, cx), ["Please put a red line under it now"], "all of it, as it was changed");
    assert_eq!(field(&ws, cx), "");
    // Live turned off: it stays in the field.
    let g = again(&ws, Pause::Secs2, cx);
    heard(&ws, g, "more", false, cx);
    type_in(&ws, "more words", cx);
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    heard(&ws, g, "more late", true, cx);
    assert_eq!((field(&ws, cx), users(&ws, cx).len()), ("more words".to_string(), 1));
}

/// "When I press Send": neither a recognizer that ends on its own nor one
/// that hears nothing more sends the words; the next one's come after.
#[gpui::test]
fn only_on_send_nothing_goes_when_a_recognizer_ends(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("live-only-send-ends");
    let (ws, cx) = open(cx);
    let g = live(&ws, Pause::OnlyOnSend, cx);
    heard(&ws, g, "one two", false, cx);
    heard(&ws, g, "one two three", true, cx);
    assert_eq!((users(&ws, cx).len(), field(&ws, cx)), (0, "one two three".to_string()), "its own final");
    let g = again(&ws, Pause::OnlyOnSend, cx);
    heard(&ws, g, "four", false, cx);
    assert_eq!(field(&ws, cx), "one two three four");
    heard(&ws, g, "(recognition error: No speech detected)", true, cx);
    assert_eq!((users(&ws, cx).len(), field(&ws, cx)), (0, "one two three four".to_string()), "nothing more heard");
    // Then Return: the final that follows sends it all.
    let g = again(&ws, Pause::OnlyOnSend, cx);
    heard(&ws, g, "five", false, cx);
    ws.update(cx, |ws, _| ws.live_ending = true);
    heard(&ws, g, "five six", true, cx);
    assert_eq!(users(&ws, cx), ["one two three four five six"]);
    // A spoken "send" that's all the next one hears.
    ws.update(cx, |ws, _| ws.live_ending = false);
    let g = again(&ws, Pause::OnlyOnSend, cx);
    heard(&ws, g, "seven", true, cx);
    let g = again(&ws, Pause::OnlyOnSend, cx);
    heard(&ws, g, "send", true, cx);
    assert_eq!(users(&ws, cx).last().unwrap(), "seven");
}

/// With a pause set, both still send.
#[gpui::test]
fn with_a_pause_a_recognizers_end_sends(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("live-pause-ends");
    let (ws, cx) = open(cx);
    for pause in [Pause::Secs1_2, Pause::Secs2, Pause::Secs3] {
        let before = users(&ws, cx).len();
        let g = live(&ws, pause, cx);
        heard(&ws, g, "one", true, cx);
        let g = again(&ws, pause, cx);
        heard(&ws, g, "two", false, cx);
        heard(&ws, g, "(recognition error: No speech detected)", true, cx);
        assert_eq!(users(&ws, cx)[before..], ["one", "two"], "{pause:?}");
    }
}

/// A final with no words takes back none that were heard.
#[gpui::test]
fn an_empty_final_loses_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("live-empty-final");
    let (ws, cx) = open(cx);
    let g = live(&ws, Pause::OnlyOnSend, cx);
    heard(&ws, g, "kept words", false, cx);
    heard(&ws, g, "", true, cx);
    assert_eq!((users(&ws, cx).len(), field(&ws, cx)), (0, "kept words".to_string()));
}
