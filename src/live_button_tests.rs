//! The composer's microphone. No test touches a real one: `mic::start`
//! refuses in tests, and the words and levels are made up.

use super::{After, GUARD, LiveSound, STILL};
use crate::agent_panel::ClaudeEvent;
use crate::app::{Provider, Workspace};
use crate::chat::RunEvent;
use crate::live_pause::Pause;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use learning_skills_speech::Transcript;
use std::time::{Duration, Instant};

fn open<'a>(cx: &'a mut TestAppContext, name: &str, p: Provider) -> (Entity<Workspace>, &'a mut VisualTestContext, impl Sized + use<>) {
    let dir = crate::persistence::held_test_dir(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        ws.chat.update(cx, |c, _| c.provider = p);
        cx.notify();
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.run_until_parked();
    (ws, cx, dir)
}

fn now(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> After {
    cx.run_until_parked();
    let a = ws.read_with(cx, |ws, cx| super::after(ws, cx));
    assert_eq!(cx.debug_bounds("agent-stop").is_some(), a.stop.is_some());
    assert_eq!(cx.debug_bounds("agent-send").is_some(), a.send.is_some());
    a
}

fn write(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.set_agent_text(text, cx);
        cx.notify();
    });
    cx.run_until_parked();
}

/// Live as it is once started, with no recognizer.
fn live(ws: &Entity<Workspace>, pause: Pause, cx: &mut VisualTestContext) -> u64 {
    let g = ws.update(cx, |ws, cx| {
        ws.live_on = true;
        ws.live_pause = pause;
        ws.live_gen += 1;
        cx.notify();
        ws.live_gen
    });
    cx.run_until_parked();
    g
}

fn hear(ws: &Entity<Workspace>, g: u64, text: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.live_heard(g, Transcript { text: text.into(), is_final: false }, cx));
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, what: &'static str) {
    let at = cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

/// The microphone was asked for.
fn asked() -> bool {
    crate::mic::LAST_ENGINE.with(|l| l.take()).is_some()
}

const NOTHING: After = After { stop: None, send: None };

/// Red only while it takes in what's said by itself; the AI's own time is
/// Send's colour, or a line beside another button.
#[test]
fn what_it_stands_on() {
    use super::{Look, look};
    use crate::ai_mark::LiveSign::{Listening, Speaking, Thinking};
    for n in 0..3 {
        let of = |sign| look(sign, false, n);
        assert_eq!(of(None), Look::Off, "{n}");
        assert_eq!(of(Some(Listening)), Look::Red, "{n}: with words typed too");
        let ai = if n == 0 { Look::Filled } else { Look::Line };
        assert_eq!((of(Some(Thinking)), of(Some(Speaking))), (ai, ai), "{n}");
        assert_eq!(look(None, true, n), Look::Red, "{n}: recording into the field");
    }
}

/// Every state of the row.
#[gpui::test]
fn what_stands_after_the_microphone(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-row", Provider::Claude);
    assert_eq!(now(&ws, cx), NOTHING, "nothing typed: the microphone alone");
    write(&ws, "words", cx);
    assert_eq!(now(&ws, cx), After { stop: None, send: Some(true) });
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.send_agent_message(window, cx);
    });
    assert_eq!(now(&ws, cx), After { stop: Some(false), send: None }, "it answers");
    write(&ws, "more", cx);
    assert_eq!(now(&ws, cx), After { stop: Some(true), send: Some(true) }, "a quiet Stop, and Send");
    let [chip, mic, stop, send] = ["ai-model-chip", "agent-mic", "agent-stop", "agent-send"].map(|s| cx.debug_bounds(s).unwrap());
    assert!(chip.right() <= mic.left());
    assert_eq!((stop.left() - mic.right(), send.left() - stop.right()), (px(6.), px(6.)));
    assert_eq!([mic, stop, send].map(|b| b.size), [size(px(28.), px(28.)); 3]);
    // Live begins while the typed question is still answered.
    write(&ws, "", cx);
    let g = live(&ws, Pause::Secs2, cx);
    assert_eq!(now(&ws, cx).stop, Some(false), "that answer keeps its Stop");
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("ok".into()))).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    assert_eq!(now(&ws, cx), NOTHING, "Live: red alone");
    hear(&ws, g, "what I say", cx);
    assert_eq!(now(&ws, cx), NOTHING, "its words go by themselves");
    write(&ws, "what I say, and typed", cx);
    assert_eq!(now(&ws, cx), After { stop: None, send: Some(true) }, "typed: Send too");
    write(&ws, "", cx);
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    let g = live(&ws, Pause::OnlyOnSend, cx);
    hear(&ws, g, "by hand", cx);
    assert_eq!(now(&ws, cx), After { stop: None, send: Some(true) }, "When I press Send: beside heard words");
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "by hand", "Live off: the words stay");
}

/// Recording what's said has Send beside it; with no AI chosen, or in a
/// quiz, the row is as it was.
#[gpui::test]
fn without_live_it_records(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-record", Provider::OpenRouter);
    assert_eq!(now(&ws, cx), NOTHING);
    let (_tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.dictate(None, rx, cx));
    assert_eq!(now(&ws, cx), After { stop: None, send: Some(true) }, "recording: Send beside it");
    assert!(cx.debug_bounds("live-is-Listening").is_none(), "with the microphone's icon");
    ws.update(cx, |ws, cx| {
        ws.stop_dictation(cx);
        ws.chat.update(cx, |c, _| c.provider = Provider::Nobody);
        cx.notify();
    });
    assert_eq!(now(&ws, cx), After { stop: None, send: Some(false) }, "nobody chosen: dimmed");
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::Claude;
            c.quiz = Some(crate::quiz::Quiz::new("sync-test".into(), "SYNC TEST".into(), None));
        });
        cx.notify();
    });
    assert_eq!(now(&ws, cx), After { stop: None, send: Some(false) }, "a quiz: dimmed");
}

/// A press turns Live on and another off, with the words kept.
#[gpui::test]
fn a_press_is_live_on_and_off(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-press", Provider::Ollama);
    asked();
    press(cx, "agent-mic");
    assert!(asked(), "Live asked for the microphone");
    // (No recogniser starts in tests: that's all it says.)
    ws.read_with(cx, |ws, cx| {
        let log = &ws.chat.read(cx).agent_log;
        assert!(ws.dictation.is_none() && matches!(&log[..], [crate::agent_panel::Line::System(t)] if t == crate::app::MIC_FAILED), "{log:?}");
    });
    let g = live(&ws, Pause::Secs2, cx);
    hear(&ws, g, "kept", cx);
    asked();
    press(cx, "agent-mic");
    assert!(!ws.read_with(cx, |ws, _| ws.live_on));
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "kept");
    assert!(!asked());
}

/// When Stop or Send goes, the microphone moves to where it was: for half a
/// second a press there turns nothing on.
#[gpui::test]
fn a_late_press_on_stop_or_send_never_turns_it_on(cx: &mut TestAppContext) {
    for by_itself in [true, false] {
        // (Anew: after a turn the panel looks for Ollama, and there's none.)
        let (ws, cx, _dir) = open(cx, "mic-guard", Provider::Ollama);
        write(&ws, "words", cx);
        asked();
        let send = cx.debug_bounds("agent-send").unwrap().center();
        let (tx, rx) = async_channel::unbounded();
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx)));
        cx.simulate_click(send, Modifiers::none());
        cx.run_until_parked();
        let stop = cx.debug_bounds("agent-stop").expect("it answers").center();
        if by_itself {
            tx.send_blocking(crate::ollama::OllamaEvent::Done(Vec::new())).unwrap();
            cx.run_until_parked();
        } else {
            cx.simulate_click(stop, Modifiers::none());
            cx.run_until_parked();
        }
        assert!(cx.debug_bounds("agent-stop").is_none());
        assert!(cx.debug_bounds("agent-mic").unwrap().contains(&stop), "it's under the pointer");
        cx.simulate_click(stop, Modifiers::none());
        cx.run_until_parked();
        assert!(!asked() && !ws.read_with(cx, |ws, _| ws.live_on || ws.dictation.is_some()), "by itself {by_itself}");
        cx.executor().advance_clock(GUARD);
        press(cx, "agent-mic");
        assert!(asked(), "after that it's a press like any other");
    }
}

/// The empty field says what Live does.
#[gpui::test]
fn the_field_says_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-words", Provider::Claude);
    let says = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        ws.read_with(cx, |ws, cx| ws.agent_field.read(cx).placeholder_words().to_string())
    };
    let before = says(cx);
    live(&ws, Pause::Secs2, cx);
    assert_eq!(says(cx), "Listening\u{2026}");
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| {
        c.agent_streaming = true;
        cx.notify();
    }));
    assert_eq!(says(cx), "Thinking\u{2026}");
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    assert_eq!(says(cx), before);
}

/// The window is drawn again only when a bar changes: never for a quiet
/// room, and not under Reduce Motion.
#[gpui::test]
fn the_bars_follow_the_voice(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-bars", Provider::Claude);
    live(&ws, Pause::Secs2, cx);
    let t0 = Instant::now();
    let ticks = |from: u64, n: u64, db: Option<f32>, cx: &mut VisualTestContext| {
        let before = crate::app::RENDERS.with(|r| r.get());
        for i in from..from + n {
            ws.update(cx, |ws, cx| ws.live_tick(t0 + Duration::from_millis(100 * i), db, cx));
            cx.run_until_parked();
        }
        crate::app::RENDERS.with(|r| r.get()) - before
    };
    ticks(0, 20, Some(-60.), cx);
    assert_eq!(ticks(20, 20, Some(-60.), cx), 0, "a quiet room");
    assert!(cx.debug_bounds("live-moving").is_none());
    let loud = ticks(40, 1, Some(-20.), cx);
    assert!(loud > 0 && cx.debug_bounds("live-moving").is_some(), "a voice");
    ticks(41, 20, Some(-60.), cx);
    assert!(cx.debug_bounds("live-moving").is_none(), "still again");
    cx.update(|_, cx| cx.set_reduce_motion(true));
    ticks(61, 2, Some(-60.), cx);
    assert_eq!(ticks(63, 5, Some(-20.), cx), 0, "Reduce Motion");
}

/// The middle bar shows the newest reading, the two beside it the one
/// before, the outer two the one before that.
#[test]
fn heights() {
    let t0 = Instant::now();
    let at = |i: u64| t0 + Duration::from_secs(i);
    let mut s = LiveSound::default();
    assert_eq!(s.heights(t0), STILL);
    assert!(!s.hear(t0, None), "no level: they stand");
    let mut after = |i: u64, loud: f32| {
        assert!(s.hear(at(i), Some(loud)));
        s.heights(at(i + 1) - Duration::from_millis(1))
    };
    let near = |a: [f32; 5], b: [f32; 5]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1), "{a:?} {b:?}");
    near(after(0, 1.), [3., 3., 16., 3., 3.]);
    near(after(1, 0.), [3., 13.5, 3., 12.5, 3.]);
    near(after(2, 0.), [9.5, 3., 3., 3., 10.]);
    near(after(3, 0.), [3.; 5]);
}

/// What VoiceOver and the hint say.
#[test]
fn its_name() {
    use super::name;
    use crate::ai_mark::LiveSign::{Listening, Speaking, Thinking};
    for (sign, says) in [(Listening, "listening"), (Thinking, "thinking"), (Speaking, "answering")] {
        assert_eq!(name(Some(sign), false, true), format!("Turn off Live, {says}"));
    }
    assert_eq!(name(None, false, true), "Turn on Live");
    assert_eq!(name(None, true, true), "Stop recording");
    assert_eq!(name(None, false, false), "Record");
}

/// Live's recognizer, a made-up one, while the AI thinks.
fn with_ears(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    let g = live(ws, Pause::Secs2, cx);
    ws.update(cx, |ws, cx| {
        ws.live_recognizer = Some(learning_skills_speech::Recognizer::idle_for_test());
        ws.chat.update(cx, |c, _| c.agent_streaming = true);
        cx.notify();
    });
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        assert!(ws.live_recognizer.is_some());
        assert_eq!(crate::ai_mark::live_sign(ws.live_on, ws.chat.read(cx)), Some(crate::ai_mark::LiveSign::Thinking));
    });
    g
}

#[track_caller]
fn closed(ws: &Entity<Workspace>, how: &str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| {
        assert!(!ws.live_on, "{how}: Live is off");
        assert!(ws.live_recognizer.is_none(), "{how}: the microphone is closed");
    });
}

/// After a silence the next recognizer starts at once; when it can't, Live
/// goes off, and so does the one before. What that one still says is never
/// sent.
#[gpui::test]
fn a_recognizer_that_cant_start_again_leaves_no_microphone_open(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-cant-start", Provider::Claude);
    let g = with_ears(&ws, cx);
    let say = |text: &str, cx: &mut VisualTestContext| {
        let on = ws.update(cx, |ws, cx| ws.live_heard(g, Transcript { text: text.into(), is_final: true }, cx));
        cx.run_until_parked();
        on
    };
    asked();
    say(&format!("{} No speech detected)", crate::chat_lines::HEARD_WRONG), cx);
    assert!(asked(), "it tried to listen again (`mic::start` refuses in tests)");
    closed(&ws, "couldn't start again", cx);
    let lines = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len());
    say("late words", cx);
    ws.read_with(cx, |ws, cx| {
        assert_eq!(ws.chat.read(cx).agent_log.len(), lines, "nothing more of it counts");
        assert_eq!(ws.agent_text(cx), "");
    });
    assert!(!asked());
}

/// Every way out of Live closes the microphone.
#[gpui::test]
fn every_way_out_of_live_closes_the_microphone(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-ways-out", Provider::Claude);
    with_ears(&ws, cx);
    press(cx, "agent-mic");
    closed(&ws, "its button", cx);
    with_ears(&ws, cx);
    cx.update(|window, cx| {
        let field = gpui::Focusable::focus_handle(&ws.read(cx).agent_field, cx);
        window.focus(&field, cx);
    });
    cx.simulate_keystrokes("escape");
    closed(&ws, "Escape", cx);
    with_ears(&ws, cx);
    ws.update(cx, |ws, cx| ws.switch_provider_to(Provider::OpenRouter, cx));
    closed(&ws, "another AI", cx);
    ws.update(cx, |ws, cx| ws.switch_provider_to(Provider::Claude, cx));
    // It fails again and again, as soon as it starts.
    let g = with_ears(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.live_errors = crate::chat_lines::DEAF_AFTER - 1;
        ws.live_heard_from = Some(Instant::now());
        ws.live_heard(g, Transcript { text: format!("{} 1101)", crate::chat_lines::HEARD_WRONG), is_final: true }, cx);
    });
    closed(&ws, "too many errors", cx);
}

/// A window that closes takes its microphone with it.
#[gpui::test]
fn a_closed_window_lets_its_microphone_go(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "mic-window", Provider::Claude);
    with_ears(&ws, cx);
    let gone = ws.downgrade();
    drop(ws);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(gone.upgrade().is_none(), "the window's own things, its recognizer too, are gone");
}
