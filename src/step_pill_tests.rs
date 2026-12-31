//! The AI's steps as one pill: what it says, that the text under it never
//! moves, how it goes from step to step, and its Undo.

use super::*;
use core::prelude::v1::test;
use crate::agent_panel::ClaudeEvent;
use crate::chat::RunEvent;
use crate::line_mark::Picture;
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::json;

fn shown(at: usize, tool: &str) -> Shown {
    Shown { at, tool: tool.into(), words: live_steps::stored_words(tool), kind: Kind::of_tool(tool), failed: false, waiting: false, missed: false, journal: None, whole: None, why: None, opens: Default::default() }
}

fn turn(tools: &[&str]) -> Turn {
    Turn { before: 1, last_text: None, running: false, steps: tools.iter().enumerate().map(|(i, t)| shown(i + 1, t)).collect(), now: None, stopped: false, said: Default::default() }
}

/// The turn's steps as changes of these notes (0: no entry).
fn with_notes(mut t: Turn, notes: &[u64]) -> Turn {
    for (s, &n) in t.steps.iter_mut().zip(notes) {
        s.journal = (n > 0).then_some(n);
    }
    t
}

fn said(t: &Turn) -> String {
    // An entry's one note has its number.
    summary(t, |id| Some(vec![DocId(id)])).whole()
}

#[test]
fn a_finished_turn_is_a_few_words() {
    let two = with_notes(turn(&["read_note", "read_note", "append_to_note", "write_note"]), &[0, 0, 7, 8]);
    assert_eq!(said(&two), "Changed 2 notes, read 2 notes");
    // Five additions to one note: one note changed.
    assert_eq!(said(&with_notes(turn(&["append_to_note"; 5]), &[7; 5])), "Changed a note");
    assert_eq!(said(&with_notes(turn(&["search", "append_to_note"]), &[0, 7])), "Changed a note, searched once");
    // A note it made and wrote in is one it made.
    assert_eq!(said(&with_notes(turn(&["create_note", "append_to_note"]), &[7, 7])), "Made a note");
    assert_eq!(said(&with_notes(turn(&["create_note", "append_to_note", "write_note"]), &[7, 7, 8])), "Made a note, changed a note");
    // The changes, then the biggest other kind; the rest is in the list.
    assert_eq!(said(&with_notes(turn(&["search", "WebSearch", "WebFetch", "read_note", "append_to_note"]), &[0, 0, 0, 0, 7])), "Changed a note, searched once");
    assert_eq!(said(&turn(&["frob_x", "view_image"])), "Used a tool, looked at a picture");
}

/// Too narrow for all of it: all but the changes goes; what didn't work
/// stays, and takes the other steps' place.
#[test]
fn a_narrow_panel_gets_a_shorter_summary() {
    let mut t = with_notes(turn(&["search", "search", "read_note", "append_to_note", "write_note", "search"]), &[0, 0, 0, 7, 8, 0]);
    t.steps[5].missed = true;
    let s = summary(&t, |id| Some(vec![DocId(id)]));
    let at = |most: usize| s.fitting(|p| p.iter().map(|w| w.0.chars().count()).sum::<usize>() <= most).into_iter().map(|p| p.0).collect::<String>();
    assert_eq!(at(99), "Changed 2 notes, 1 didn\u{2019}t work");
    // No room for that either: the noun goes, before a word is cut.
    assert_eq!(at(10), "Changed 2, 1 didn\u{2019}t work");
    assert_eq!(s.whole(), at(99), "on hover and for VoiceOver, all of it");
    let bare = |tools: &[&str]| summary(&turn(tools), |_| None).shorter.pop();
    assert_eq!(bare(&["append_to_note", "write_note"]).as_deref(), Some("2 changes"), "opened again");
    assert_eq!(bare(&["create_note", "add_page"]), None, "made what?");
    // Searches alone have nothing shorter.
    assert_eq!(summary(&turn(&["search", "search"]), |_| None).shorter, Vec::<String>::new());
}

/// One step alone: its own words. A chat opened again has no labels and no
/// entries: plain words, how many changes.
#[test]
fn one_step_and_a_chat_opened_again() {
    let mut one = turn(&["search"]);
    one.steps[0].words = "Searched for \u{201C}naga\u{201D}".into();
    assert_eq!(said(&one), "Searched for \u{201C}naga\u{201D}");
    assert_eq!(said(&turn(&["read_note"])), "Read a note");
    assert_eq!(said(&turn(&["read_note", "read_note", "append_to_note", "write_note"])), "Made 2 changes, read 2 notes");
}

/// The turn's steps, each on the note with this uid ("": not known).
fn on_notes(mut t: Turn, notes: &[&str]) -> Turn {
    for (s, n) in t.steps.iter_mut().zip(notes) {
        s.opens = if n.is_empty() { Opens::Nothing } else { Opens::Note((*n).into()) };
    }
    t
}

/// A note read or changed several times is one note, the same number in a
/// chat opened again (no entries) as before. Where a step of that kind
/// doesn't know its note, all are counted as steps, as before.
#[test]
fn a_note_read_again_is_one_note() {
    let tools = ["read_note", "read_note", "read_note", "append_to_note", "write_note", "append_to_note"];
    let known = on_notes(turn(&tools), &["a", "a", "b", "a", "a", "b"]);
    assert_eq!(said(&known), "Changed 2 notes, read 2 notes", "opened again");
    // While it's fresh, an entry may name more notes than its step's own.
    assert_eq!(said(&with_notes(known.clone(), &[0, 0, 0, 7, 8, 9])), "Changed 2 notes, read 2 notes", "as it ran");
    assert_eq!(said(&on_notes(turn(&["read_note"; 7]), &["a"; 7])), "Read a note");
    // One of a kind isn't known: that kind as before, the other by notes.
    assert_eq!(said(&on_notes(turn(&tools), &["a", "", "a", "a", "a", "a"])), "Changed a note, read 3 notes");
    assert_eq!(said(&on_notes(turn(&tools), &["a", "a", "a", "a", "", "a"])), "Made 3 changes, read a note");
    // One it made and wrote in is one it made, opened again too.
    assert_eq!(said(&on_notes(turn(&["create_note", "append_to_note"]), &["a", "a"])), "Made a note");
    assert_eq!(said(&on_notes(turn(&["create_note", "append_to_note", "write_note"]), &["a", "a", "b"])), "Made a note, changed a note");
    // Steps left out of the words are still counted as steps.
    assert_eq!(said(&on_notes(turn(&["search", "WebSearch", "read_note", "read_note", "append_to_note"]), &["", "", "a", "a", "a"])), "Changed a note, read a note");
    // One that didn't work isn't counted.
    let mut t = on_notes(turn(&["read_note", "read_note", "read_note"]), &["a", "a", ""]);
    t.steps[2].missed = true;
    assert_eq!(said(&t), "Read a note, 1 didn\u{2019}t work");
}

/// What didn't work, and a stop, are in the summary; the first in red.
#[test]
fn a_failed_and_a_stopped_step_are_said() {
    let mut t = turn(&["read_note", "read_note", "search"]);
    t.steps[1].missed = true;
    let s = summary(&t, |_| None);
    assert_eq!(s.whole(), "Read a note, 1 didn\u{2019}t work");
    assert_eq!(s.pieces().iter().filter(|p| p.1).map(|p| p.0.as_str()).collect::<Vec<_>>(), ["1 didn\u{2019}t work"]);
    for s in &mut t.steps {
        s.missed = true;
    }
    assert_eq!(said(&t), "3 steps didn\u{2019}t work");
    let mut t = turn(&["read_note", "search"]);
    t.steps[1].failed = true;
    t.stopped = true;
    assert_eq!(said(&t), "Read a note, then stopped");
    t.steps[0].failed = true;
    assert_eq!(said(&t), "Stopped");
    // Its change was made before the stop: it counts.
    t.steps[1] = Shown { failed: true, journal: Some(7), ..shown(2, "append_to_note") };
    t.steps[0].failed = false;
    assert_eq!(said(&t), "Changed a note, read a note, then stopped");
    // Alone and cut off: nothing was made.
    let mut t = turn(&["create_note"]);
    (t.steps[0].failed, t.stopped) = (true, true);
    assert_eq!(said(&t), "Stopped");
    // One that didn't work, then the stop.
    let mut t = turn(&["read_note", "search"]);
    (t.steps[0].missed, t.steps[1].failed, t.stopped) = (true, true, true);
    assert_eq!(said(&t), "A step didn\u{2019}t work, then stopped");
    // Alone, and it didn't work: its words, red.
    let mut t = turn(&["read_note"]);
    t.steps[0].missed = true;
    t.steps[0].words = "Couldn't read a note".into();
    assert_eq!(summary(&t, |_| None).pieces(), [("Couldn't read a note".to_string(), true)]);
}

/// Every tool the app has shows an icon that is in the app.
#[test]
fn every_tool_has_its_icon() {
    use gpui::AssetSource;
    for tool in crate::mcp::TOOLS.iter().copied().chain(["WebSearch", "WebFetch", "frob_x"]) {
        let name = icon_of(tool);
        assert!(crate::design::icons::Assets.load(&format!("icons/{name}.svg")).unwrap().is_some(), "{tool}: {name}");
        assert!(tool == "frob_x" || name != "snail", "{tool} has none of its own");
    }
}

#[test]
fn voiceover_says_the_step_and_what_a_click_does() {
    assert_eq!(spoken("Looking for \u{201C}a\u{201D}\u{2026}", 0, true, false, false), "Looking for \u{201C}a\u{201D}");
    assert_eq!(spoken("Thinking", 2, true, true, false), "Thinking. 2 steps, closed. Shows the steps");
    assert_eq!(spoken("Read 2 notes", 2, false, true, true), "Read 2 notes, open. Hides the steps");
    assert_eq!(spoken("Read a note", 1, false, false, false), "Read a note");
}

// ---- from step to step ----

fn step_face(at: usize) -> Face {
    Face { mark: Mark::Line(Picture::Book), words: vec![(format!("step {at}"), false)], step: Some(at), icon: Some("search"), upto: at, over: false, whole: None }
}

fn over() -> Face {
    Face { mark: Mark::Line(Picture::Tick), words: vec![("Searched 9 times".into(), false)], step: None, icon: None, upto: usize::MAX, over: true, whole: None }
}

/// Steps that come faster than they can be read: each shown stays `MIN`,
/// then the newest, those between skipped; the turn's end waits for none.
#[test]
fn fast_steps_dont_flicker_and_the_end_doesnt_wait() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let mut s = Stage::new((1, 1, 1), step_face(1), t0);
    let mut seen = vec![1];
    for i in 1..=40 {
        // A new step every 40 ms.
        let wait = s.go(step_face(1 + i), ms(40 * i as u64), false);
        let at = s.face.step.unwrap();
        if seen.last() != Some(&at) {
            seen.push(at);
        } else {
            assert!(wait.is_some_and(|w| w <= MIN), "it says when to look again");
        }
    }
    assert_eq!(seen, [1, 14, 27, 40], "every 520 ms, the newest");
    assert_eq!(s.go(over(), ms(1601), false), None);
    assert!(s.face.over, "at once");
}

/// A state between two steps shows only if it lasts, and never holds the
/// next step up for long.
#[test]
fn a_moments_thinking_between_steps_isnt_shown() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let thinking = || Face { mark: Mark::Thinking, words: vec![("Thinking\u{2026}".into(), false)], step: None, icon: None, upto: 2, over: false, whole: None };
    let mut s = Stage::new((1, 1, 1), step_face(1), t0);
    assert!(s.go(thinking(), ms(900), false).is_some());
    assert_eq!(s.go(step_face(2), ms(950), false), None);
    assert_eq!(s.face.step, Some(2), "straight on");
    assert_eq!(s.go(thinking(), ms(1500), false), Some(STATE));
    assert_eq!(s.go(thinking(), ms(1750), false), None);
    assert_eq!(s.face, thinking(), "it lasted");
    assert_eq!(s.go(step_face(3), ms(1800), false), Some(Duration::from_millis(200)));
    assert_eq!(s.go(step_face(3), ms(2000), false), None);
}

/// A step's words learnt later are said at once.
#[test]
fn a_steps_own_words_dont_wait() {
    let t0 = Instant::now();
    let mut s = Stage::new((1, 1, 1), step_face(1), t0);
    let mut named = step_face(1);
    named.words = vec![("Looking for \u{201C}a\u{201D}\u{2026}".into(), false)];
    assert_eq!(s.go(named.clone(), t0 + Duration::from_millis(10), false), None);
    assert_eq!(s.face, named);
}

/// The change is over in under half a second, and still: no change at all.
#[test]
fn it_settles_and_under_reduce_motion_never_moves() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    for still in [false, true] {
        let mut s = Stage::new((1, 1, 1), step_face(1), t0);
        assert_eq!(s.glide(100., t0, still), 100.);
        assert!(!s.settle(t0), "nothing moves at first");
        s.go(step_face(2), ms(600), still);
        s.set_minis(vec![(1, "search", false)], ms(600), still);
        let w = s.glide(200., ms(600), still);
        assert_eq!(w, if still { 200. } else { 100. });
        assert_eq!(s.settle(ms(600)), !still);
        assert_eq!(s.drawn_minis(ms(600))[0].1, if still { 1. } else { 0. });
        let w = s.glide(200., ms(700), still);
        assert!(still || w > 100. && w < 200., "on its way: {w}");
        assert_eq!(s.glide(200., ms(1000), still), 200.);
        assert!(!s.settle(ms(1000)), "there");
    }
}

// ---- in a window ----

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    (ws, cx)
}

fn guard(name: &str) -> impl Sized + use<> {
    crate::persistence::held_test_dir(&format!("pill-{name}"))
}

fn send(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> async_channel::Sender<RunEvent> {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("Find my notes about shaders.", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    tx
}

fn ev(tx: &async_channel::Sender<RunEvent>, e: RunEvent, cx: &mut VisualTestContext) {
    tx.send_blocking(e).unwrap();
    cx.run_until_parked();
}

fn tool(tx: &async_channel::Sender<RunEvent>, name: &str, args: serde_json::Value, cx: &mut VisualTestContext) {
    ev(tx, RunEvent::Claude(ClaudeEvent::ToolUse(format!("mcp__learning-skills-app__{name}"))), cx);
    let (reply, _got) = std::sync::mpsc::channel();
    let name = name.to_string();
    gpui::TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new(&name, args, reply), cx));
    cx.run_until_parked();
}

fn text(tx: &async_channel::Sender<RunEvent>, t: &str, cx: &mut VisualTestContext) {
    ev(tx, RunEvent::Claude(ClaudeEvent::MessageStart), cx);
    ev(tx, RunEvent::Claude(ClaudeEvent::Delta(t.into())), cx);
}

/// Time passes, and what moves arrives.
fn wait(ms: u64, cx: &mut VisualTestContext) {
    for _ in 0..ms.div_ceil(50) {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

fn at(id: String, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(id.into_boxed_str()))
}

fn press(id: &str, cx: &mut VisualTestContext) {
    let b = at(id.into(), cx).unwrap_or_else(|| panic!("{id} isn't drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    wait(400, cx);
}

fn pills_drawn(cx: &mut VisualTestContext) -> Vec<usize> {
    (0..40).filter(|i| at(format!("agent-pill-{i}"), cx).is_some()).collect()
}

fn rows(cx: &mut VisualTestContext) -> Vec<usize> {
    (0..40).filter(|i| at(format!("agent-step-{i}"), cx).is_some()).collect()
}

fn minis(cx: &mut VisualTestContext) -> Vec<usize> {
    (0..40).filter(|i| at(format!("agent-pill-mini-{i}"), cx).is_some()).collect()
}

/// The words the running (or just finished) turn's pill shows.
fn says(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, _| ws.step_pill.stage.borrow().as_ref().map(|s| s.face.whole.clone().unwrap_or_else(|| s.face.text())).unwrap_or_default())
}

fn notes(ws: &Entity<Workspace>, titles: &[&str], cx: &mut VisualTestContext) -> Vec<DocId> {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let ids = titles.iter().map(|t| sh.library.create_note(*t, None).unwrap()).collect();
            crate::persistence::save_changes(&mut sh.library);
            ids
        })
    })
}

fn md(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).map(learning_skills_core::format::markdown::to_markdown)).unwrap_or_default()
}

fn append(tx: &async_channel::Sender<RunEvent>, id: DocId, words: &str, cx: &mut VisualTestContext) {
    tool(tx, "append_to_note", json!({ "id_or_slug": id.0.to_string(), "markdown": words }), cx);
}

/// `key` pressed and let go, as on a keyboard: GPUI makes a click of the
/// two on a focused button (`simulate_keystrokes` only presses).
fn key(key: &'static str, cx: &mut VisualTestContext) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_event(gpui::KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

/// The pill's top, from the bottom of the text of line `i`.
fn under(i: usize, cx: &mut VisualTestContext) -> f32 {
    f32::from(at("agent-pill-1".into(), cx).expect("the pill").top() - at(format!("agent-reply-{i}"), cx).expect("the text").bottom())
}

/// One pill for the whole turn, right under your message and then right
/// under the last text, while it's written and once it's over; a step after
/// a text shows under that text. The text itself never moves.
#[gpui::test]
fn one_pill_a_turn_right_under_the_text(cx: &mut TestAppContext) {
    let _g = guard("under-text");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    assert_eq!(pills_drawn(cx), [1], "from Send");
    let top = at("agent-pill-1".into(), cx).unwrap();
    assert_eq!(top.size.height, px(HEIGHT));
    let message = at("agent-message-0".into(), cx).unwrap();
    assert!((px(0.)..px(48.)).contains(&(top.top() - message.bottom())), "under the message");
    text(&tx, "Let me look.", cx); // 1, then the steps after it
    wait(300, cx);
    let first = at("agent-reply-1".into(), cx).unwrap();
    assert!(first.top() < top.bottom(), "the text is where the pill was");
    let is_under = |i: usize, cx: &mut VisualTestContext, when: &str| {
        assert_eq!(pills_drawn(cx), [1], "{when}: one pill");
        assert_eq!(under(i, cx), GAP, "{when}: right under the text");
        assert_eq!(at("agent-message-0".into(), cx).unwrap(), message, "{when}: the message");
        assert_eq!(at("agent-reply-1".into(), cx).unwrap().origin, first.origin, "{when}: the first text");
        assert_eq!(rows(cx), [0; 0], "{when}: no rows between the text");
    };
    is_under(1, cx, "writing");
    tool(&tx, "search", json!({ "query": "a" }), cx); // 2
    wait(600, cx);
    is_under(1, cx, "a search");
    assert_eq!(says(&ws, cx), "Looking for \u{201C}a\u{201D}\u{2026}");
    append(&tx, id, "SYNC TEST one", cx); // 3
    is_under(1, cx, "an edit");
    text(&tx, "Added it.", cx); // 4
    wait(300, cx);
    is_under(4, cx, "more text");
    let second = at("agent-reply-4".into(), cx).unwrap();
    ev(&tx, RunEvent::Done, cx);
    for ms in [0, 50, 400] {
        wait(ms, cx);
        is_under(4, cx, "the end");
        assert_eq!(at("agent-reply-4".into(), cx).unwrap().origin, second.origin, "the end: the last text");
    }
    assert_eq!(says(&ws, cx), "Changed a note, searched once");
    let (pill, copy) = (at("agent-pill-1".into(), cx).unwrap(), at("agent-copy-4".into(), cx).expect("Copy"));
    assert_eq!((copy.center().y, copy.right() + px(SLOT_GAP)), (pill.center().y, pill.left()), "Copy starts the line");
    assert_eq!(pill.left(), top.left(), "the words are where they were while it ran");
}

/// The text grows: the pill sets off from where it was, goes down without
/// a jump, and the new line isn't drawn over by it; under Reduce Motion
/// it's there at once.
#[gpui::test]
fn it_glides_down_with_the_text(cx: &mut TestAppContext) {
    let _g = guard("glides");
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    text(&tx, "SYNC TEST one.\n\n", cx);
    wait(400, cx);
    assert_eq!(under(1, cx), GAP);
    let pill = |cx: &mut VisualTestContext| at("agent-pill-1".into(), cx).unwrap().top();
    let was = pill(cx);
    let more = |cx: &mut VisualTestContext| ev(&tx, RunEvent::Claude(ClaudeEvent::Delta("SYNC TEST two.\n\nSYNC TEST three.\n\n".into())), cx);
    more(cx);
    let (mut last, mut frames, mut on_the_way) = (was, 0, 0);
    while frames < 40 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let now = pill(cx);
        assert!(now >= last, "never back up: {last:?}, {now:?}");
        // The text shows down to the pill's gap, no further.
        let cut = ws.read_with(cx, |ws, _| ws.step_pill.cut.get());
        match under(1, cx) < GAP - 0.5 {
            true => {
                on_the_way += 1;
                assert_eq!(cut.map(|c| (f32::from(now - c) - GAP).abs() < 0.6), Some(true), "{cut:?} above {now:?}");
            }
            false => assert!(cut.is_none_or(|c| (f32::from(now - c) - GAP).abs() < 0.6)),
        }
        (last, frames) = (now, frames + 1);
    }
    assert!(on_the_way > 3, "it glides: {on_the_way} frames");
    assert!(last > was + px(20.));
    assert_eq!((under(1, cx), ws.read_with(cx, |ws, _| ws.step_pill.cut.get())), (GAP, None), "there");
    assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0, "and at rest");
    cx.update(|_, cx| cx.set_reduce_motion(true));
    wait(600, cx);
    more(cx);
    wait(100, cx);
    assert_eq!(under(1, cx), GAP, "Reduce Motion: at once");
}

/// How it goes, worked out by hand.
#[test]
fn a_slide_counts_only_the_texts_growth() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let laid = |message: f32, place: f32, now: Instant| Slide { key: (1, 1, 1), width: px(300.), message: px(message), place: px(place), from: px(0.), since: now };
    let room = px(0.)..px(800.);
    let first = laid(50., 20., t0).after(None, false, room.clone());
    assert_eq!(first.by(t0), px(0.), "at first it's there");
    let grew = laid(50., 42., ms(100)).after(Some(first), false, room.clone());
    assert_eq!(grew.by(ms(100)), px(-22.), "drawn where it was");
    assert_eq!(grew.by(ms(340)), px(0.), "there after 240 ms");
    let half = grew.by(ms(150));
    assert!(half > px(-22.) && half < px(0.));
    // Scrolled on its way: it goes on as it was.
    let scrolled = laid(10., 42., ms(150)).after(Some(grew), false, room.clone());
    assert_eq!(scrolled.by(ms(150)), half);
    // More text on its way: from where it is.
    let more = laid(50., 64., ms(150)).after(Some(grew), false, room.clone());
    assert!((more.by(ms(150)) - (half - px(22.))).abs() < px(0.01));
    // The view went up with the text: it stays where it's seen.
    assert_eq!(laid(28., 42., ms(100)).after(Some(first), true, room.clone()).by(ms(100)), px(0.));
    // Out of sight, at another width, in another turn: there at once.
    let far = laid(50., 900., t0).after(None, false, room.clone());
    assert_eq!(laid(50., 922., ms(100)).after(Some(far), false, room.clone()).by(ms(100)), px(0.));
    assert_eq!(Slide { width: px(200.), ..laid(50., 42., ms(100)) }.after(Some(first), false, room.clone()).by(ms(100)), px(0.));
    assert_eq!(Slide { key: (1, 2, 5), ..laid(50., 42., ms(100)) }.after(Some(first), false, room).by(ms(100)), px(0.));
}

/// It says the step that runs; the finished ones are small icons,
/// each once; at the end they go, and the words are the summary.
#[gpui::test]
fn it_goes_from_step_to_step_and_ends_as_a_summary(cx: &mut TestAppContext) {
    let _g = guard("steps");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    assert_eq!(says(&ws, cx), "Getting ready\u{2026}");
    wait(600, cx);
    for (i, q) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
        tool(&tx, "search", json!({ "query": q }), cx);
        wait(600, cx);
        assert_eq!(says(&ws, cx), format!("Looking for \u{201C}{q}\u{201D}\u{2026}"));
        assert_eq!(minis(cx), [0; 0], "its icon is at the left already, search {i}");
    }
    text(&tx, "Found them.", cx);
    wait(600, cx);
    assert_eq!((says(&ws, cx), minis(cx)), ("Writing the answer\u{2026}".into(), vec![5]));
    assert!(cx.debug_bounds("line-pencil").is_some(), "the pencil while it writes");
    ev(&tx, RunEvent::Done, cx);
    assert_eq!(says(&ws, cx), "Searched 5 times", "at once");
    wait(500, cx);
    assert_eq!(minis(cx), [0; 0], "gathered in");
    assert!(cx.debug_bounds("agent-working").is_none());
}

/// Each small icon once, by the icon and not the tool; the last three, the
/// newest at the right; and not the one at the left.
#[test]
fn a_small_icon_is_there_once() {
    let icons = |tools: &[&str], left: Option<&'static str>| small_icons(turn(tools).steps.iter(), left).into_iter().map(|m| (m.0, m.1)).collect::<Vec<_>>();
    let read = Some("file-text");
    assert_eq!(icons(&["search", "search"], read), [(2, "search")]);
    assert_eq!(icons(&["search", "read_note"], Some("search")), [(2, "file-text")]);
    assert_eq!(icons(&["search", "read_note", "search"], None), [(2, "file-text"), (3, "search")], "nothing left out while it thinks");
    assert_eq!(icons(&["append_to_note", "write_note"], read), [(2, "pencil")], "two tools, one icon");
    assert_eq!(icons(&["search", "read_note", "list_notes", "write_note"], None), [(2, "file-text"), (3, "list"), (4, "pencil")]);
    // Again, of a newer step: it doesn't come in once more.
    let t0 = Instant::now();
    let mut s = Stage::new((1, 1, 1), step_face(1), t0);
    s.set_minis(vec![(1, "search", false)], t0, true);
    s.set_minis(vec![(2, "search", false)], t0, false);
    assert!(!s.settle(t0), "nothing moves");
    s.set_minis(vec![(2, "search", false), (3, "file-text", false)], t0, false);
    assert_eq!(s.drawn_minis(t0), [((2, "search", false), 1.), ((3, "file-text", false), 0.)], "only the new one comes in");
}

/// The same as drawn: two searches, then a read; and a search after it. The
/// opened list, the summary and VoiceOver still have every step.
#[gpui::test]
fn two_searches_have_one_small_icon(cx: &mut TestAppContext) {
    let _g = guard("one-icon");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    wait(600, cx);
    for q in ["a", "b"] {
        tool(&tx, "search", json!({ "query": q }), cx); // 1, 2
        wait(600, cx);
    }
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx); // 3
    wait(600, cx);
    assert_eq!(minis(cx), [2], "one search icon beside the read");
    tool(&tx, "search", json!({ "query": "c" }), cx); // 4
    wait(600, cx);
    assert_eq!(minis(cx), [3], "the read's alone while it searches");
    text(&tx, "Here.", cx);
    wait(600, cx);
    assert_eq!(minis(cx), [3, 4]);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    assert_eq!(says(&ws, cx), "Searched 3 times, read a note");
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 2, 3, 4]);
}

/// Steps that end in a moment: the shown one stays half a second, then the
/// newest; the answer and the turn's end come as fast as they come.
#[gpui::test]
fn quick_steps_hold_and_the_answer_doesnt_wait(cx: &mut TestAppContext) {
    let _g = guard("quick");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    wait(600, cx);
    for q in ["a", "b", "c"] {
        tool(&tx, "search", json!({ "query": q }), cx);
    }
    assert_eq!(says(&ws, cx), "Looking for \u{201C}a\u{201D}\u{2026}", "held");
    text(&tx, "Found them.", cx);
    assert!(cx.debug_bounds("agent-reply-4").is_some(), "the answer is there already");
    assert_eq!(says(&ws, cx), "Looking for \u{201C}a\u{201D}\u{2026}");
    // Nothing else comes: the pill looks again by itself.
    cx.executor().advance_clock(MIN);
    cx.run_until_parked();
    assert_eq!(says(&ws, cx), "Writing the answer\u{2026}", "the newest");
    ev(&tx, RunEvent::Done, cx);
    assert_eq!(says(&ws, cx), "Searched 3 times");
}

/// A click opens every step in order, each change with its own Undo;
/// another closes them; Enter and Space do the same.
#[gpui::test]
fn a_click_opens_every_step_with_its_undo(cx: &mut TestAppContext) {
    let _g = guard("open");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "a" }), cx); // 1
    append(&tx, id, "SYNC TEST one", cx); // 2
    append(&tx, id, "SYNC TEST two", cx); // 3
    text(&tx, "Added them.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    assert!(cx.debug_bounds("agent-pill-undo-1").is_some(), "Undo without opening it");
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 2, 3], "every step, none folded");
    assert!(at("agent-step-undo-2".into(), cx).is_some() && at("agent-step-undo-3".into(), cx).is_some() && at("agent-step-undo-1".into(), cx).is_none());
    press("agent-step-undo-3", cx);
    assert!(at("agent-step-undone-3".into(), cx).is_some() && !md(&ws, id, cx).contains("two") && md(&ws, id, cx).contains("one"), "that one alone");
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [0; 0], "closed");
    let focus = ws.read_with(cx, |ws, _| ws.edit_fold_focus.borrow().get(&1).cloned()).expect("its focus");
    cx.update(|window, cx| window.focus(&focus, cx));
    for (name, want) in [("enter", vec![1, 2, 3]), ("enter", vec![]), ("space", vec![1, 2, 3]), ("space", vec![])] {
        key(name, cx);
        wait(200, cx);
        assert_eq!(rows(cx), want, "{name}: once a press");
    }
}

/// The row's Undo takes back every change of the turn, in every note; one
/// undone by itself already is passed over.
#[gpui::test]
fn undo_takes_back_the_whole_turn(cx: &mut TestAppContext) {
    let _g = guard("undo");
    let (ws, cx) = open(cx);
    let n = notes(&ws, &["SYNC TEST A", "SYNC TEST B"], cx);
    let before = [md(&ws, n[0], cx), md(&ws, n[1], cx)];
    let tx = send(&ws, cx);
    append(&tx, n[0], "SYNC TEST one", cx); // 1
    append(&tx, n[1], "SYNC TEST two", cx); // 2
    text(&tx, "And more.", cx); // 3
    assert!(cx.debug_bounds("agent-pill-undo-1").is_none(), "the whole turn's only once it's over");
    press("agent-pill-1", cx);
    assert!(at("agent-step-1".into(), cx).is_some() && at("agent-step-undo-1".into(), cx).is_none(), "and each change's too");
    append(&tx, n[0], "SYNC TEST three", cx); // 4
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    assert_eq!(rows(cx), [1, 2, 4], "opened while it ran, still open");
    assert_eq!(says(&ws, cx), "Changed 2 notes");
    press("agent-step-undo-2", cx);
    assert_eq!(says(&ws, cx), "Changed 2 notes, 1 undone");
    press("agent-pill-undo-1", cx);
    assert_eq!([md(&ws, n[0], cx), md(&ws, n[1], cx)], before);
    assert!(cx.debug_bounds("agent-pill-undo-1").is_none(), "nothing left");
    assert_eq!(says(&ws, cx), "Changed 2 notes, undone");
}

/// Your own words in what the AI changed are kept by the Undo, and it says
/// that not all went back.
#[gpui::test]
fn undo_keeps_what_you_wrote_since(cx: &mut TestAppContext) {
    let _g = guard("undo-mine");
    let (ws, cx) = open(cx);
    let id = ws.read_with(cx, |ws, _| ws.current.unwrap());
    // The note it opens with is long: a rewrite this short would ask first.
    // "second" is there before, so the AI's change and yours are to one block.
    let args = json!({ "id_or_slug": id.0.to_string(), "markdown": "first\n\nsecond" });
    ws.update(cx, |ws, cx| ws.apply_tool_call("write_note", &args, crate::mcp::Asked::Yes, cx)).unwrap();
    cx.run_until_parked();
    let tx = send(&ws, cx);
    tool(&tx, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "first\n\nsecond, by the assistant" }), cx);
    text(&tx, "Rewritten.", cx);
    ev(&tx, RunEvent::Done, cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let b = ed.core.doc.blocks[1].id;
            ed.core.sel = Some(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: b, offset: 0 }));
            ed.core.insert("mine: ");
        });
        ws.save_current(cx);
    });
    wait(500, cx);
    press("agent-pill-undo-1", cx);
    assert!(md(&ws, id, cx).contains("mine: "));
    let e = crate::ai_journal::journal().entries.last().cloned().unwrap();
    assert!(e.undone && e.outcome.is_some());
    assert!(says(&ws, cx).ends_with("undone"), "{}", says(&ws, cx));
    press("agent-pill-1", cx);
    assert!(at("agent-step-why-1".into(), cx).is_some(), "said under its row");
}

/// A step that didn't work: said in the pill; opened, its row says why.
#[gpui::test]
fn a_step_that_didnt_work_says_why(cx: &mut TestAppContext) {
    let _g = guard("missed");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    tool(&tx, "read_note", json!({ "id_or_slug": "nope" }), cx);
    tool(&tx, "search", json!({ "query": "a" }), cx);
    text(&tx, "It isn't there.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    assert_eq!(says(&ws, cx), "Searched once, 1 didn\u{2019}t work");
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 2]);
    assert!(at("agent-step-why-1".into(), cx).is_some() && at("agent-step-why-2".into(), cx).is_none());
    // The only step: it opens too, for its reason.
    let tx = send(&ws, cx);
    tool(&tx, "read_note", json!({ "id_or_slug": "nope" }), cx);
    text(&tx, "No.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    assert_eq!(says(&ws, cx), "Couldn't read a note");
    let step = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().rposition(|l| live_steps::tool_of(l).is_some()).unwrap());
    press(&format!("agent-pill-{step}"), cx);
    assert!(at(format!("agent-step-why-{step}"), cx).is_some());
}

/// Stopped in the middle of a step: it says so, and that step's row has
/// the cross.
#[gpui::test]
fn a_stopped_turn_says_so(cx: &mut TestAppContext) {
    let _g = guard("stopped");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "a" }), cx);
    tool(&tx, "search", json!({ "query": "b" }), cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.stop(cx)));
    cx.run_until_parked();
    assert_eq!(says(&ws, cx), "Searched once, then stopped");
    wait(500, cx);
    assert!(cx.debug_bounds("agent-pill-icon").is_none(), "no mark once it's over");
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 2]);
    let t = ws.read_with(cx, |ws, cx| pills(ws, &ws.chat.read(cx).agent_log.clone(), cx).remove(&1).unwrap());
    assert_eq!(t.steps.iter().map(live_steps::mark).collect::<Vec<_>>(), ["\u{2713}", "\u{2715}"]);
    drop(tx);
}

/// No step: the pill goes at the end, and leaves no room behind; nothing
/// jumps, also where the chat's end is followed.
#[gpui::test]
fn an_answer_alone_has_no_pill_and_no_gap(cx: &mut TestAppContext) {
    let _g = guard("no-steps");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    text(&tx, "Hello.", cx);
    wait(300, cx);
    assert_eq!((pills_drawn(cx), under(1, cx)), (vec![1], GAP));
    let was = at("agent-reply-1".into(), cx).unwrap();
    ev(&tx, RunEvent::Done, cx);
    for ms in [0, 500] {
        wait(ms, cx);
        assert_eq!(pills_drawn(cx), [0; 0]);
        assert_eq!(at("agent-reply-1".into(), cx).unwrap().origin, was.origin);
    }
    assert_eq!(at("agent-copy-1".into(), cx).unwrap().top(), was.bottom() + px(2.), "Copy right under the text");
    assert!(cx.debug_bounds("agent-pill-room").is_none(), "no room left");
    // A long one, followed.
    let tx = send(&ws, cx); // 2
    text(&tx, &"SYNC TEST a line.\n\n".repeat(60), cx); // 3
    wait(300, cx);
    let down = cx.debug_bounds("agent-to-bottom").expect("\u{2193}").center();
    cx.simulate_click(down, Modifiers::none());
    wait(300, cx);
    let bottom = |cx: &mut VisualTestContext| at("agent-reply-3".into(), cx).unwrap().bottom();
    let mut last = bottom(cx);
    ev(&tx, RunEvent::Done, cx);
    let still = motion::system_reduced();
    for _ in 0..30 {
        let now = bottom(cx);
        assert!(still || (now - last).abs() < px(HEIGHT / 4.), "no jump: {last:?}, {now:?}");
        last = now;
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("agent-pill-room").is_none(), "no room left");
}

/// Another chat whose first pill is at the same line: nothing of this
/// one's is in it, not even on its way out.
#[gpui::test]
fn another_chat_starts_its_own_pill(cx: &mut TestAppContext) {
    let _g = guard("switch");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "a" }), cx);
    text(&tx, "Here.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    let step = live_steps::stored_line("read_note", None);
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.show_chat(Some(1), vec![Line::User("q".into()), step.clone(), step, Line::Assistant("Hm.".into())], None);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(pills_drawn(cx), [1]);
    assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0, "nothing on its way from the other chat");
}

/// Live's turns have their pill under their text too, and Live turned off
/// leaves no room.
#[gpui::test]
fn lives_pill_is_under_its_text(cx: &mut TestAppContext) {
    let _g = guard("live");
    let (ws, cx) = open(cx);
    let log = |cx: &mut VisualTestContext, lines: Vec<Line>, runs: bool| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, cx| {
                c.agent_log.extend(lines);
                c.agent_streaming = runs;
                cx.notify();
            })
        });
        wait(300, cx);
    };
    log(cx, vec![Line::User("q".into()), Line::Assistant(String::new())], true);
    assert_eq!(pills_drawn(cx), [1]);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.agent_log[1] = Line::Assistant("Yes.".into())));
    log(cx, vec![], true);
    assert_eq!((pills_drawn(cx), under(1, cx)), (vec![1], GAP));
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.finish_reply(cx)));
    wait(300, cx);
    assert_eq!(pills_drawn(cx), [0; 0]);
    assert!(cx.debug_bounds("agent-pill-room").is_none());
}

/// A chat opened again: one closed pill a turn, in plain words; a click
/// opens it, without Undo.
#[gpui::test]
fn a_chat_opened_again_has_its_closed_pills(cx: &mut TestAppContext) {
    let _g = guard("reopened");
    let (ws, cx) = open(cx);
    let t = |tool: &str| live_steps::stored_line(tool, None);
    let say = |s: &str| Line::Assistant(s.into());
    let log = vec![
        Line::User("q".into()),
        t("read_note"), // 1
        say("Hm."),
        t("read_note"),      // 3
        t("append_to_note"), // 4
        say("Done."),
        Line::User("again".into()), // 6
        say("Yes."),
        Line::User("and".into()), // 8
        t("search"),              // 9
        Line::System(crate::chat::STOPPED.into()),
    ];
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.show_chat(Some(1), log, None);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!((pills_drawn(cx), rows(cx)), (vec![1, 9], vec![]));
    let all = ws.read_with(cx, |ws, cx| {
        let log = ws.chat.read(cx).agent_log.clone();
        let p = pills(ws, &log, cx);
        [1, 9].map(|i| summary(&p[&i], |_| None).whole())
    });
    assert_eq!(all, ["Made a change, read 2 notes", "Searched, then stopped"]);
    assert_eq!(under(5, cx), GAP, "right under the answer");
    let (copy, pill) = (at("agent-copy-5".into(), cx).unwrap(), at("agent-pill-1".into(), cx).unwrap());
    assert_eq!(copy.center().y, pill.center().y, "Copy's place is in it");
    assert!(at("agent-pill-9".into(), cx).unwrap().top() >= at("agent-message-8".into(), cx).unwrap().bottom());
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 3, 4]);
    assert!(at("agent-pill-undo-1".into(), cx).is_none() && at("agent-step-undo-4".into(), cx).is_none());
}

/// A locked note's title is in nothing the pill shows, running or over.
#[gpui::test]
fn a_locked_title_is_never_in_the_pill(cx: &mut TestAppContext) {
    let _g = guard("locked");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST secret"], cx)[0];
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[id], true).unwrap());
    let tx = send(&ws, cx);
    wait(600, cx);
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx);
    assert_eq!(says(&ws, cx), "Reading a note\u{2026}");
    text(&tx, "No.", cx);
    ev(&tx, RunEvent::Done, cx);
    assert_eq!(says(&ws, cx), "Couldn't read a note");
    let t = ws.read_with(cx, |ws, cx| pills(ws, &ws.chat.read(cx).agent_log.clone(), cx).remove(&1).unwrap());
    assert!(!format!("{t:?}").contains("secret"));
}

/// The view stays at the message as a long answer takes the pill out of
/// sight: its state shows above the message field, and nowhere twice, and
/// nothing is drawn for a pill nobody sees. The arrow goes to the pill.
#[gpui::test]
fn out_of_view_its_state_is_above_the_field(cx: &mut TestAppContext) {
    let _g = guard("away");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    assert!(cx.debug_bounds("agent-activity").is_none());
    ev(&tx, RunEvent::Claude(ClaudeEvent::Delta("SYNC TEST a line that is long enough to wrap.\n\n".repeat(60))), cx);
    wait(200, cx);
    assert!(cx.debug_bounds("agent-activity").is_some(), "out of view");
    let held = ws.read_with(cx, |ws, _| (ws.sent.held.get(), ws.agent_scroll.offset().y));
    assert!(held.0);
    // (Its words are done changing.)
    wait(1500, cx);
    for _ in 0..3 {
        ev(&tx, RunEvent::Claude(ClaudeEvent::Delta("SYNC TEST more.\n\n".into())), cx);
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0, "no frames for it");
        assert_eq!(ws.read_with(cx, |ws, _| (ws.sent.held.get(), ws.agent_scroll.offset().y)), held, "the view stays");
    }
    let down = cx.debug_bounds("agent-to-bottom").expect("\u{2193}").center();
    cx.simulate_click(down, gpui::Modifiers::none());
    wait(300, cx);
    let whole = |cx: &mut VisualTestContext| {
        let (pill, room) = (at("agent-pill-1".into(), cx).unwrap(), at("agent-scroll".into(), cx).unwrap());
        assert!(pill.top() >= room.top() && pill.bottom() <= room.bottom(), "{pill:?} in {room:?}");
        pill.top()
    };
    let seen_at = whole(cx);
    assert!(cx.debug_bounds("agent-activity").is_none(), "at the pill");
    // Followed, the text goes up and the pill stays: it doesn't hop.
    ev(&tx, RunEvent::Claude(ClaudeEvent::Delta("SYNC TEST more.\n\n".into())), cx);
    for _ in 0..8 {
        assert!((whole(cx) - seen_at).abs() < px(1.), "it stays where it's seen");
        wait(50, cx);
    }
    ev(&tx, RunEvent::Done, cx);
    assert!(cx.debug_bounds("agent-activity").is_none());
}

/// A finished turn is worked out once, not in every frame, and again when
/// one of its steps changes afterwards.
#[gpui::test]
fn a_finished_turn_is_worked_out_once(cx: &mut TestAppContext) {
    let _g = guard("kept");
    let (ws, cx) = open(cx);
    for _ in 0..2 {
        let tx = send(&ws, cx);
        tool(&tx, "search", json!({ "query": "a" }), cx);
        tool(&tx, "search", json!({ "query": "b" }), cx);
        text(&tx, "Here.", cx);
        ev(&tx, RunEvent::Done, cx);
    }
    let first = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| pills(ws, &ws.chat.read(cx).agent_log.clone(), cx).remove(&1).unwrap());
    let was = first(&ws, cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(Rc::ptr_eq(&was, &first(&ws, cx)));
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.steps.get_mut(&1).unwrap().missed = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let now = first(&ws, cx);
    assert!(!Rc::ptr_eq(&was, &now) && now.steps[0].missed);
}

/// Between changes nothing is drawn again; the line moves in the scene,
/// and stands still once its picture is finished.
/// Under Reduce Motion a change asks for no frame.
#[gpui::test]
fn at_rest_no_frame_is_asked_for(cx: &mut TestAppContext) {
    let _g = guard("rest");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    let asked = |cx: &mut VisualTestContext| cx.update(|window, cx| window.simulate_next_frame(cx));
    let quiet = |cx: &mut VisualTestContext, when: &str| {
        wait(1200, cx);
        let before = crate::app::RENDERS.with(|r| r.get());
        for _ in 0..5 {
            assert_eq!(asked(cx), 0, "{when}");
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
        }
        assert_eq!(crate::app::RENDERS.with(|r| r.get()), before, "{when}");
    };
    quiet(cx, "thinking");
    tool(&tx, "search", json!({ "query": "a" }), cx);
    if !motion::system_reduced() {
        assert!(asked(cx) > 0, "the change moves");
    }
    quiet(cx, "a step");
    assert!(cx.debug_bounds("line-book").is_some() && cx.debug_bounds("mark-moving").is_none(), "finished");
    cx.update(|_, cx| cx.set_reduce_motion(true));
    wait(600, cx);
    tool(&tx, "search", json!({ "query": "b" }), cx);
    assert_eq!(says(&ws, cx), "Looking for \u{201C}b\u{201D}\u{2026}");
    assert_eq!(asked(cx), 0, "at once");
    assert_eq!(minis(cx), [0; 0]);
    text(&tx, "Here.", cx);
    ev(&tx, RunEvent::Done, cx);
    assert_eq!(says(&ws, cx), "Searched 2 times");
    assert!(cx.debug_bounds("agent-pill-icon").is_none() && cx.debug_bounds("mark-moving").is_none(), "done, at once");
    cx.update(|_, cx| cx.set_reduce_motion(false));
    quiet(cx, "over");
    assert!(cx.debug_bounds("agent-pill-icon").is_none() && cx.debug_bounds("mark-moving").is_none());
}

/// The mark for each thing the assistant does. Another step with the same
/// picture leaves it standing; another picture is drawn anew.
#[gpui::test]
fn each_state_shows_its_picture(cx: &mut TestAppContext) {
    let _g = guard("pictures");
    let (ws, cx) = open(cx);
    if motion::system_reduced() {
        return;
    }
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    let shows = |cx: &mut VisualTestContext| {
        let all = ["thinking-circles", "line-book", "line-pencil", "mark-app-window"].into_iter().filter(|n| cx.debug_bounds(n).is_some()).collect::<Vec<_>>();
        (all, cx.debug_bounds("mark-moving").is_some())
    };
    assert_eq!(shows(cx), (vec!["thinking-circles"], true), "starting");
    wait(4000, cx);
    assert_eq!(shows(cx), (vec!["thinking-circles"], true), "thinking goes on");
    tool(&tx, "search", json!({ "query": "a" }), cx);
    wait(600, cx);
    assert_eq!(shows(cx), (vec!["line-book"], true), "searching");
    wait(600, cx);
    assert_eq!(shows(cx), (vec!["line-book"], false), "drawn once");
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx);
    wait(600, cx);
    assert_eq!(shows(cx), (vec!["line-book"], false), "reading: the same book stands");
    append(&tx, id, "SYNC TEST one", cx);
    wait(600, cx);
    assert_eq!(shows(cx), (vec!["line-pencil"], true), "writing in a note");
    tool(&tx, "get_context", json!({}), cx);
    wait(600, cx);
    assert_eq!(shows(cx), (vec!["mark-app-window"], false), "a tool with its own icon");
    text(&tx, "Here.", cx);
    wait(600, cx);
    assert_eq!(shows(cx), (vec!["line-pencil"], true), "writing the answer");
    ev(&tx, RunEvent::Done, cx);
    wait(400, cx);
    assert_eq!(shows(cx), (vec![], false), "done: Copy is in its place");
    assert!(at("agent-copy-5".into(), cx).is_some());
}

/// Under Reduce Motion each picture is there at once, finished, and
/// nothing moves; the words are the same.
#[gpui::test]
fn reduce_motion_shows_finished_pictures(cx: &mut TestAppContext) {
    let _g = guard("still");
    let (ws, cx) = open(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    let still = |cx: &mut VisualTestContext, picture: &'static str| {
        assert!(cx.debug_bounds(picture).is_some(), "{picture}");
        assert!(cx.debug_bounds("mark-moving").is_none(), "{picture} stands still");
    };
    still(cx, "thinking-circles");
    tool(&tx, "search", json!({ "query": "a" }), cx);
    wait(600, cx);
    still(cx, "line-book");
    append(&tx, id, "SYNC TEST one", cx);
    wait(600, cx);
    still(cx, "line-pencil");
    text(&tx, "Here.", cx);
    ev(&tx, RunEvent::Done, cx);
    assert!(cx.debug_bounds("agent-pill-icon").is_none() && cx.debug_bounds("mark-moving").is_none());
    assert!(!says(&ws, cx).is_empty(), "the words stay");
}

/// An error instead of an answer: stopped. One that came after the answer
/// (a microphone not allowed) changes nothing of it.
#[gpui::test]
fn a_later_error_leaves_the_summary(cx: &mut TestAppContext) {
    let _g = guard("broke");
    let (ws, cx) = open(cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "a" }), cx);
    ev(&tx, RunEvent::Err("it broke".into()), cx);
    ev(&tx, RunEvent::Done, cx);
    wait(600, cx);
    assert_eq!(says(&ws, cx), "Stopped");
    cx.update(|_, cx| ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.agent_log.clear())));
    let tx = send(&ws, cx);
    for q in ["a", "b"] {
        tool(&tx, "search", json!({ "query": q }), cx);
    }
    text(&tx, "Two notes", cx);
    ev(&tx, RunEvent::Done, cx);
    cx.update(|_, cx| ws.update(cx, |ws, cx| ws.chat_line(Line::Error("SYNC TEST: no microphone".into()), cx)));
    wait(600, cx);
    assert_eq!(says(&ws, cx), "Searched 2 times");
}

/// "Fade menus and popovers" off is for menus: the pill still turns from
/// step to step. Under Reduce Motion it doesn't, whatever the switch says.
#[gpui::test]
fn the_pill_moves_with_the_menus_fades_off(cx: &mut TestAppContext) {
    // (In this order, as `sent_lift`'s tests lock them.)
    let _g = guard("no-fades");
    let _held = motion::FADES_HELD.lock().unwrap_or_else(|e| e.into_inner());
    if motion::system_reduced() {
        return;
    }
    let (ws, cx) = open(cx);
    motion::set_fades(false);
    let tx = send(&ws, cx);
    let asked = |cx: &mut VisualTestContext| cx.update(|window, cx| window.simulate_next_frame(cx));
    wait(1500, cx);
    assert_eq!(asked(cx), 0, "at rest");
    tool(&tx, "search", json!({ "query": "a" }), cx);
    assert!(asked(cx) > 0, "the change moves");
    for (fades, query) in [(false, "b"), (true, "c")] {
        motion::set_fades(fades);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        wait(1500, cx);
        assert_eq!(asked(cx), 0);
        tool(&tx, "search", json!({ "query": query }), cx);
        assert_eq!(says(&ws, cx), format!("Looking for \u{201C}{query}\u{201D}\u{2026}"), "at once");
        assert_eq!(asked(cx), 0, "nothing moves, fades {fades}");
    }
    motion::set_fades(true);
}

/// In the narrowest panel a long step's pill ends inside it.
#[gpui::test]
fn a_long_steps_pill_stays_in_the_panel(cx: &mut TestAppContext) {
    let _g = guard("narrow");
    let (ws, cx) = open(cx);
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            ws.set_agent_width(crate::agent_panel::AGENT_MIN_W, window, false);
            cx.notify();
        })
    });
    let id = notes(&ws, &["SYNC TEST a title that is much longer than the panel is wide, on purpose"], cx)[0];
    let tx = send(&ws, cx);
    wait(600, cx);
    tool(&tx, "search", json!({ "query": "a" }), cx);
    wait(600, cx);
    append(&tx, id, "SYNC TEST one", cx);
    let inside = |cx: &mut VisualTestContext, when: &str| {
        let (pill, panel) = (at("agent-pill-1".into(), cx).unwrap(), at("agent-panel".into(), cx).unwrap());
        assert!(pill.right() <= panel.right() - px(12.), "{when}: {pill:?} in {panel:?}");
    };
    for _ in 0..12 {
        inside(cx, "on its way");
        wait(50, cx);
    }
    assert!(at("agent-pill-mini-1".into(), cx).unwrap().right() <= at("agent-pill-1".into(), cx).unwrap().right(), "the small icons too");
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    inside(cx, "over");
    let (pill, undo) = (at("agent-pill-1".into(), cx).unwrap(), at("agent-pill-undo-1".into(), cx).unwrap());
    assert!(undo.left() >= pill.right(), "Undo beside it");
}

/// In the narrowest panel what didn't work, the stop and the chevron's
/// room stay whole in the pill, beside the turn's Undo.
#[gpui::test]
fn what_went_wrong_stays_in_the_narrowest_panel(cx: &mut TestAppContext) {
    let _g = guard("narrow-missed");
    let (ws, cx) = open(cx);
    cx.update(|window, cx| {
        ws.update(cx, |ws, cx| {
            ws.set_agent_width(crate::agent_panel::AGENT_MIN_W, window, false);
            cx.notify();
        })
    });
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    for q in ["a", "b"] {
        tool(&tx, "search", json!({ "query": q }), cx);
    }
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx);
    tool(&tx, "read_note", json!({ "id_or_slug": "nope" }), cx);
    append(&tx, id, "SYNC TEST one", cx);
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    assert_eq!(says(&ws, cx), "Changed a note, 1 didn\u{2019}t work", "the whole of it, for VoiceOver and on hover");
    let shown = ws.read_with(cx, |ws, _| ws.step_pill.stage.borrow().as_ref().unwrap().face.text());
    assert!(shown.starts_with("Changed ") && shown.ends_with("1 didn\u{2019}t work"), "{shown}");
    let (pill, red, undo) = (at("agent-pill-1".into(), cx).unwrap(), at("agent-pill-missed".into(), cx).unwrap(), at("agent-pill-undo-1".into(), cx).unwrap());
    assert!(red.size.width > px(40.) && red.right() <= pill.right() - px(PAD + SMALL), "{red:?} in {pill:?}");
    assert!(undo.left() >= pill.right() && undo.right() <= at("agent-panel".into(), cx).unwrap().right());
}

/// Dark: its words and icons can be told from the panel.
#[gpui::test]
fn it_can_be_read_in_dark_too(cx: &mut TestAppContext) {
    let _g = guard("dark");
    let (ws, cx) = open(cx);
    for look in [crate::settings::Appearance::Light, crate::settings::Appearance::Dark] {
        ws.update_in(cx, |ws, window, cx| { ws.store_setting(&crate::settings::Change::Appearance(look), window, cx); });
        cx.run_until_parked();
        for (name, c) in [("words", color::muted_foreground()), ("icon", color::primary()), ("missed", live_steps::cross_color())] {
            let fill = color::agent_surface();
            assert!((c.l - fill.l).abs() > 0.2, "{look:?} {name}: {c:?} on {fill:?}");
        }
    }
}

// ---- the opened list ----

fn row_places(rows: &[Row]) -> Vec<(char, Vec<usize>)> {
    let at = |s: &[Shown]| s.iter().map(|s| s.at).collect();
    rows.iter().map(|r| match r { Row::Step(s) => ('s', vec![s.at]), Row::Note(s) => ('n', at(s)), Row::Kind(_, s) => ('k', at(s)) }).collect()
}

/// Five steps are listed as they came; six in groups: the changes a note
/// each, what didn't work, then a row for each other kind.
#[test]
fn more_than_five_steps_are_grouped() {
    let tools = ["search", "append_to_note", "read_note", "write_note", "read_note", "search"];
    let uids = ["", "a", "a", "a", "b", ""];
    let of = |n: usize| listed(&on_notes(turn(&tools[..n]), &uids), |_| None);
    let five = of(5);
    assert_eq!((five.changes.len(), row_places(&five.rest)), (0, (1..=5).map(|i| ('s', vec![i])).collect()));
    let six = of(6);
    assert_eq!(row_places(&six.changes), [('n', vec![2, 4])]);
    assert_eq!(row_places(&six.rest), [('k', vec![1, 6]), ('k', vec![3, 5])]);
    // What didn't work is never in a group; one of a kind is that step.
    let mut t = on_notes(turn(&tools), &uids);
    t.steps[2].missed = true;
    let l = listed(&t, |_| None);
    assert_eq!(row_places(&l.rest), [('s', vec![3]), ('k', vec![1, 6]), ('s', vec![5])]);
    // One action on several notes is a row of its own.
    let l = listed(&with_notes(on_notes(turn(&tools), &uids), &[0, 7, 0, 8]), |id| Some(if id == 7 { vec![DocId(1), DocId(2)] } else { vec![DocId(1)] }));
    assert_eq!(row_places(&l.changes), [('s', vec![2]), ('s', vec![4])]);
    // While it runs, the step under way is last.
    let mut t = on_notes(turn(&tools), &uids);
    (t.running, t.now) = (true, Some(6));
    assert_eq!(row_places(&listed(&t, |_| None).rest), [('s', vec![1]), ('k', vec![3, 5]), ('s', vec![6])]);
}

#[test]
fn a_rest_of_one_is_never_hidden() {
    assert_eq!([5, 6, 7, 30].map(at_first), [5, 6, 5, 5]);
}

#[test]
fn how_much_is_undone_is_said() {
    let c = |undone: bool, note: u64| Change { id: 0, undone, redo: false, may_redo: false, outcome: None, notes: vec![DocId(note)], time: String::new() };
    assert_eq!(undone_words(&[c(false, 1), c(false, 2)]), None);
    assert_eq!(undone_words(&[c(true, 1), c(true, 2)]).as_deref(), Some("undone"));
    assert_eq!(undone_words(&[c(true, 1), c(false, 2)]).as_deref(), Some("1 undone"));
    assert_eq!(undone_words(&[c(true, 1), c(false, 1)]).as_deref(), Some("1 change undone"));
    assert_eq!(under_undone("Undone; both versions kept in \u{201C}A\u{201D}"), "Both versions kept in \u{201C}A\u{201D}");
}

/// A finished turn that adds a line to each of these notes, in order, and
/// a long answer; the view at its end. Its line is at 1.
fn added_to(notes: &[DocId], ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let tx = send(ws, cx);
    for (i, id) in notes.iter().enumerate() {
        append(&tx, *id, &format!("SYNC TEST change {}.", i + 1), cx);
    }
    text(&tx, &"SYNC TEST an answer.\n\n".repeat(60), cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    let down = cx.debug_bounds("agent-to-bottom").expect("\u{2193}").center();
    cx.simulate_click(down, Modifiers::none());
    wait(100, cx);
}

fn many(n: usize, ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<DocId> {
    let titles: Vec<String> = (1..=n).map(|i| format!("SYNC TEST {i}")).collect();
    notes(ws, &titles.iter().map(String::as_str).collect::<Vec<_>>(), cx)
}

/// Six changed notes are all listed; of seven five are, and "Show 2 more".
/// The line clicked stays where it is, and its Undo takes back the hidden
/// ones too.
#[gpui::test]
fn a_long_list_shows_the_first_five(cx: &mut TestAppContext) {
    long_list(6, cx);
}

#[gpui::test]
fn a_longer_list_hides_the_rest(cx: &mut TestAppContext) {
    long_list(7, cx);
}

fn long_list(n: usize, cx: &mut TestAppContext) {
    let _g = guard("long-list");
    let (ws, cx) = open(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    let ids = many(n, &ws, cx);
    let before: Vec<String> = ids.iter().map(|id| md(&ws, *id, cx)).collect();
    added_to(&ids, &ws, cx);
    let was = at("agent-pill-1".into(), cx).unwrap();
    press("agent-pill-1", cx);
    assert_eq!(at("agent-pill-1".into(), cx).unwrap().origin, was.origin, "it stays under the pointer");
    let more = format!("agent-steps-more-Changes-{}", ws.read_with(cx, |ws, cx| pills(ws, &ws.chat.read(cx).agent_log.clone(), cx)[&1].key().unwrap()));
    if n == 6 {
        assert_eq!(rows(cx).len(), 6);
        assert!(at(more, cx).is_none(), "one row alone is never hidden");
        return;
    }
    assert_eq!(rows(cx).len(), 5);
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.scroll_to_bottom();
        cx.notify();
    });
    wait(100, cx);
    press(&more, cx);
    assert_eq!(rows(cx).len(), 7);
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.scroll_to_bottom();
        cx.notify();
    });
    wait(100, cx);
    press(&more, cx);
    assert_eq!(rows(cx).len(), 5, "fewer again");
    press("agent-pill-undo-1", cx);
    assert_eq!(ids.iter().map(|id| md(&ws, *id, cx)).collect::<Vec<_>>(), before, "the hidden ones too");
}

/// A note changed three times is one row; its Undo gives the note as it
/// was before the first, and leaves the other notes' changes.
#[gpui::test]
fn a_note_changed_three_times_is_one_row(cx: &mut TestAppContext) {
    let _g = guard("three-times");
    let (ws, cx) = open(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    let n = many(4, &ws, cx);
    let before = md(&ws, n[0], cx);
    added_to(&[n[0], n[1], n[0], n[2], n[0], n[3]], &ws, cx);
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 2, 4, 6], "a row a note");
    // (Its end may be under the message field.)
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.scroll_to_bottom();
        cx.notify();
    });
    wait(100, cx);
    press("agent-step-undo-1", cx);
    assert_eq!(md(&ws, n[0], cx), before);
    assert!(md(&ws, n[1], cx).contains("change 2"), "the others stay");
    assert!(at("agent-step-undone-1".into(), cx).is_some() && at("agent-step-undo-1".into(), cx).is_none());
    assert_eq!(says(&ws, cx), "Changed 4 notes, 1 undone");
}

/// Among thirty steps the one that didn't work is a row of its own, with
/// why, without opening a group; a group opens to its first five.
#[gpui::test]
fn a_failure_among_thirty_is_seen(cx: &mut TestAppContext) {
    let _g = guard("thirty");
    let (ws, cx) = open(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    let tx = send(&ws, cx);
    for i in 1..=30 {
        match i {
            17 => tool(&tx, "read_note", json!({ "id_or_slug": "nope" }), cx),
            _ => tool(&tx, "search", json!({ "query": format!("q{i}") }), cx),
        }
    }
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    assert_eq!(says(&ws, cx), "Searched 29 times, 1 didn\u{2019}t work");
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [17]);
    assert!(at("agent-step-why-17".into(), cx).is_some());
    press("agent-steps-kind-1", cx);
    assert_eq!(rows(cx), [1, 2, 3, 4, 5, 17]);
    press("agent-steps-more-Steps-1", cx);
    assert_eq!(rows(cx).len(), 30);
    // Closed and opened again: folded.
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    wait(100, cx);
    press("agent-pill-1", cx);
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [17]);
}

/// A chat opened again, or after a restart, still has its Undos; an entry
/// that left the Undo list leaves its row without one.
#[gpui::test]
fn undo_is_there_after_a_restart(cx: &mut TestAppContext) {
    let _g = guard("restart");
    let (ws, cx) = open(cx);
    let n = notes(&ws, &["SYNC TEST A", "SYNC TEST B"], cx);
    let before = md(&ws, n[0], cx);
    let tx = send(&ws, cx);
    append(&tx, n[0], "SYNC TEST one", cx); // 1
    append(&tx, n[1], "SYNC TEST two", cx); // 2
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    // As at a start: the list is read from its file.
    crate::ai_journal::journal().entries.clear();
    crate::ai_journal::load_at_start();
    reopen(&ws, cx);
    press("agent-pill-1", cx);
    press("agent-step-undo-1", cx);
    assert_eq!(md(&ws, n[0], cx), before);
    assert!(at("agent-step-undone-1".into(), cx).is_some() && at("agent-step-undo-2".into(), cx).is_some());
    reopen(&ws, cx);
    press("agent-pill-1", cx);
    assert!(at("agent-step-undone-1".into(), cx).is_some(), "still undone");
    let gone = crate::ai_journal::journal().entries.last().unwrap().id;
    crate::ai_undo_file::open_at(&crate::ai_undo_file::path()).unwrap().execute("DELETE FROM entries WHERE id = ?", [gone as i64]).unwrap();
    crate::ai_journal::journal().entries.pop();
    reopen(&ws, cx);
    press("agent-pill-1", cx);
    assert!(at("agent-step-2".into(), cx).is_some() && at("agent-step-undo-2".into(), cx).is_none(), "no change, no button");
}

/// Whether Settings' "Other AI changes" has change `id` (other tests' are
/// in the same journal).
fn other(id: u64, ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, cx| crate::ai_activity::rows(ws.lib(cx), ws.chat.read(cx)).iter().any(|r| r.id == id))
}

fn last_entry() -> u64 {
    crate::ai_journal::journal().entries.last().unwrap().id
}

/// While a chat runs, once it's saved, in the history and after a restart
/// its changes are under its answer; once it's deleted, in the list, where
/// they can still be undone and made again.
#[gpui::test]
fn a_deleted_chats_changes_are_listed(cx: &mut TestAppContext) {
    let _g = guard("others-deleted");
    let (ws, cx) = open(cx);
    let n = notes(&ws, &["SYNC TEST A"], cx);
    let before = md(&ws, n[0], cx);
    let tx = send(&ws, cx);
    append(&tx, n[0], "SYNC TEST one", cx);
    let id = last_entry();
    assert!(!other(id, &ws, cx), "while it runs");
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    assert!(!other(id, &ws, cx), "saved");
    let chat = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).expect("saved");
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    cx.run_until_parked();
    assert!(!other(id, &ws, cx), "in the history");
    crate::ai_journal::journal().entries.clear();
    crate::ai_journal::load_at_start();
    assert!(!other(id, &ws, cx), "after a restart");
    // As a round with the iPhone does it: in the library, with nobody here told.
    crate::persistence::delete_chat(chat).unwrap();
    assert!(other(id, &ws, cx), "deleted");
    ws.update(cx, |ws, cx| ws.undo_ai_entry(id, cx));
    cx.run_until_parked();
    assert_eq!(md(&ws, n[0], cx), before);
    let row = ws.read_with(cx, |ws, cx| crate::ai_activity::rows(ws.lib(cx), ws.chat.read(cx)).into_iter().find(|r| r.id == id)).expect("still listed");
    assert_eq!((row.undone, row.redo), (Some(true), true));
}

/// A step that can't be surely told in its chat any more: its change is
/// listed, and only that one.
#[gpui::test]
fn a_change_whose_step_isnt_known_is_listed(cx: &mut TestAppContext) {
    let _g = guard("others-unknown");
    let (ws, cx) = open(cx);
    let n = notes(&ws, &["SYNC TEST A", "SYNC TEST B"], cx);
    let tx = send(&ws, cx);
    append(&tx, n[0], "SYNC TEST one", cx);
    let lost = last_entry();
    append(&tx, n[1], "SYNC TEST two", cx);
    let kept = last_entry();
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    cx.run_until_parked();
    assert!(!other(lost, &ws, cx) && !other(kept, &ws, cx));
    crate::ai_undo_file::open_at(&crate::ai_undo_file::path()).unwrap().execute("DELETE FROM chat_steps WHERE entry = ?", [lost as i64]).unwrap();
    assert!(other(lost, &ws, cx) && !other(kept, &ws, cx));
}

// ---- what a step opens ----

fn current(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<DocId> {
    ws.read_with(cx, |ws, _| ws.current)
}

/// A step's row opens its note; its Undo undoes and opens nothing. A note
/// that's gone is said, and the chat stays as it is.
#[gpui::test]
fn a_step_opens_its_note(cx: &mut TestAppContext) {
    let _g = guard("opens-note");
    let (ws, cx) = open(cx);
    let ids = notes(&ws, &["SYNC TEST A", "SYNC TEST B"], cx);
    let was = current(&ws, cx);
    let tx = send(&ws, cx);
    tool(&tx, "read_note", json!({ "id_or_slug": ids[0].0.to_string() }), cx); // 1
    append(&tx, ids[1], "SYNC TEST added", cx); // 2
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    let log = ws.read_with(cx, |ws, cx| format!("{:?}", ws.chat.read(cx).agent_log));
    press("agent-pill-1", cx);
    press("agent-step-undo-2", cx);
    assert!(!md(&ws, ids[1], cx).contains("added"));
    assert_eq!(current(&ws, cx), was, "Undo opened nothing");
    press("agent-step-open-1", cx);
    assert_eq!(current(&ws, cx), Some(ids[0]));
    press("agent-step-open-2", cx);
    assert_eq!(current(&ws, cx), Some(ids[1]));
    assert_eq!(rows(cx), [1, 2], "the list is still open");
    assert_eq!(ws.read_with(cx, |ws, cx| format!("{:?}", ws.chat.read(cx).agent_log)), log);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.remove(ids[0])));
    press("agent-step-open-1", cx);
    assert_eq!(current(&ws, cx), Some(ids[1]));
    assert!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text()).is_some_and(|n| n.contains("isn\u{2019}t there")));
}

/// Notes made after your yes open from their own steps, also when both
/// lines were there before the first was asked about.
#[gpui::test]
fn a_note_made_after_a_yes_opens(cx: &mut TestAppContext) {
    use crate::ai_ask::AskHost;
    let _g = guard("asked-note");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, learning_skills_core::ai_access::Trust::AskEach.key());
    let tx = send(&ws, cx);
    let args = ["SYNC TEST made A", "SYNC TEST made B"].map(|t| json!({ "title": t, "markdown": "x" }));
    for a in &args {
        for e in [ClaudeEvent::ToolUse("mcp__learning-skills-app__create_note".into()), ClaudeEvent::ToolInput(a.to_string()), ClaudeEvent::BlockEnd] {
            ev(&tx, RunEvent::Claude(e), cx);
        }
    }
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps.values().filter(|s| s.waiting).count()), 2, "both asked for");
    for args in args {
        let (reply, _got) = std::sync::mpsc::channel();
        let mut call = crate::mcp_bridge::Call::new("create_note", args, reply);
        call.turn = ws.read_with(cx, |ws, cx| Some(ws.chat.read(cx).journal_turn));
        let asked = gpui::TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(call, cx)).expect("it asks");
        ws.update_in(cx, |ws, window, cx| crate::ai_ask::settle(asked, crate::ai_ask::Answer::Yes, |tool, args| ws.apply_answered(tool, args, window, cx)));
        cx.run_until_parked();
    }
    text(&tx, "Made.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    press("agent-pill-1", cx);
    for (step, made) in [(1, "SYNC TEST made A"), (2, "SYNC TEST made B")] {
        press(&format!("agent-step-open-{step}"), cx);
        let title = ws.read_with(cx, |ws, cx| ws.lib(cx).get(ws.current.unwrap()).unwrap().title.text.clone());
        assert_eq!(title, made);
    }
    // Made after a yes, they have an Undo as any other change does.
    assert!(at("agent-step-undo-1".into(), cx).is_some() && at("agent-step-undo-2".into(), cx).is_some());
    press("agent-pill-undo-1", cx);
    let left = ws.read_with(cx, |ws, cx| ws.lib(cx).roots().iter().filter(|&&id| ws.lib(cx).get(id).unwrap().title.text.starts_with("SYNC TEST made")).count());
    assert_eq!(left, 0);
}

/// A new note you said no to, didn't answer about, or that couldn't be
/// made after your yes: its step says so, never "Made a note".
#[gpui::test]
fn a_note_not_made_after_all_says_so(cx: &mut TestAppContext) {
    use crate::ai_ask::{Answer, AskHost};
    let _g = guard("not-made");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, learning_skills_core::ai_access::Trust::AskEach.key());
    let ask = |ws: &Entity<Workspace>, answer: Answer, cx: &mut VisualTestContext| {
        let tx = send(ws, cx);
        ev(&tx, RunEvent::Claude(ClaudeEvent::ToolUse("mcp__learning-skills-app__create_note".into())), cx);
        let (reply, _got) = std::sync::mpsc::channel();
        let args = json!({ "title": "SYNC TEST new", "markdown": "x" });
        let asked = gpui::TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("create_note", args, reply), cx)).expect("it asks");
        // (The AI's tools set to "may read" while the card was open.)
        if answer == Answer::Yes {
            crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, learning_skills_core::ai_access::Trust::ReadOnly.key());
        }
        ws.update_in(cx, |ws, window, cx| crate::ai_ask::settle(asked, answer, |tool, args| ws.apply_answered(tool, args, window, cx)));
        cx.run_until_parked();
        text(&tx, "Not made.", cx);
        ev(&tx, RunEvent::Done, cx);
        wait(700, cx);
        ws.read_with(cx, |ws, cx| {
            let c = ws.chat.read(cx);
            let s = &c.steps[c.steps.keys().max().unwrap()];
            (s.done.clone(), s.missed, s.why)
        })
    };
    let words = "Couldn't make a note \u{201C}SYNC TEST new\u{201D}".to_string();
    assert_eq!(ask(&ws, Answer::Keep, cx), (words.clone(), true, Some(live_steps::Why::SaidNo)));
    assert_eq!(says(&ws, cx), words);
    assert_eq!(ask(&ws, Answer::TimedOut, cx), (words.clone(), true, Some(live_steps::Why::NoAnswer)));
    assert_eq!(ask(&ws, Answer::Yes, cx), (words, true, Some(live_steps::Why::ReadOnly)));
}

/// A question left from another chat never says what a step here opens.
#[gpui::test]
fn another_chats_question_opens_nothing_here(cx: &mut TestAppContext) {
    let _g = guard("asked-elsewhere");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, learning_skills_core::ai_access::Trust::AskEach.key());
    let tx = send(&ws, cx);
    tool(&tx, "create_note", json!({ "title": "SYNC TEST there", "markdown": "x" }), cx); // 1
    let opens = ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.show_chat(None, vec![Line::User("q".into())], None);
            c.tool_called("create_note", &json!({ "title": "SYNC TEST here" }), cx); // 1 here too
            c.asked_step_opens("create_note", Opens::Note("other".into()));
            c.steps[&1].opens.clone()
        })
    });
    assert_eq!(opens, Opens::Nothing);
    let (asked, ..) = crate::ai_ask::question().unwrap();
    crate::ai_ask::settle(asked, crate::ai_ask::Answer::Keep, |_, _| unreachable!());
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| !ws.chat.read(cx).steps[&1].missed), "nor does its no");
}

/// Stop with the question open, and a later step there already: the asked
/// one was stopped, he didn't say no.
#[gpui::test]
fn stop_while_its_asked_isnt_a_no(cx: &mut TestAppContext) {
    let _g = guard("asked-stop");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, learning_skills_core::ai_access::Trust::AskEach.key());
    let tx = send(&ws, cx);
    let args = json!({ "title": "SYNC TEST new", "markdown": "x" });
    for (name, args) in [("create_note", &args), ("search", &json!({ "query": "a" }))] {
        for e in [ClaudeEvent::ToolUse(format!("mcp__learning-skills-app__{name}")), ClaudeEvent::ToolInput(args.to_string()), ClaudeEvent::BlockEnd] {
            ev(&tx, RunEvent::Claude(e), cx);
        }
    }
    let (reply, _got) = std::sync::mpsc::channel();
    gpui::TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("create_note", args, reply), cx)).expect("it asks");
    ws.update(cx, |ws, cx| ws.stop_ai(cx));
    cx.run_until_parked();
    assert!(!crate::ai_ask::asking());
    let step = ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps[&1].clone());
    assert!(step.failed && !step.missed && step.why.is_none(), "{step:?}");
}

/// A search unfolds what it gave the assistant, each opening its note, in
/// the same list. A lone search's pill opens straight to them; one that found
/// nothing says so.
#[gpui::test]
fn a_search_unfolds_what_it_found(cx: &mut TestAppContext) {
    let _g = guard("unfolds");
    let (ws, cx) = open(cx);
    let ids = notes(&ws, &["SYNC TEST zebra one", "SYNC TEST zebra two", "SYNC TEST zebra three", "SYNC TEST zebra four"], cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "zebra" }), cx); // 1
    text(&tx, "Found.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    // Made after the search: not what it gave.
    notes(&ws, &["SYNC TEST zebra five"], cx);
    press("agent-pill-1", cx);
    let hits = |cx: &mut VisualTestContext| (0..9).filter(|n| at(format!("agent-step-hit-1-{n}"), cx).is_some()).count();
    assert_eq!(hits(cx), 4, "straight to what it found");
    assert!(at("agent-step-open-1".into(), cx).is_none(), "its words aren't there twice");
    press("agent-step-hit-1-0", cx);
    assert!(current(&ws, cx).is_some_and(|id| ids.contains(&id)));
    press("agent-pill-1", cx);
    assert_eq!(hits(cx), 0, "folded again");
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "qqxxzz" }), cx);
    text(&tx, "None.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    let place = *pills_drawn(cx).last().unwrap();
    press(&format!("agent-pill-{place}"), cx);
    assert!(at(format!("agent-step-none-{place}"), cx).is_some() && at(format!("agent-step-open-{place}"), cx).is_none());
}

/// Notes locked after the turn are in none of it: not as a hit, not as a
/// row to click, not in a step's words, not by a click already on its way.
#[gpui::test]
fn a_note_locked_since_is_gone_from_the_list(cx: &mut TestAppContext) {
    let _g = guard("locked-since");
    let (ws, cx) = open(cx);
    let ids = notes(&ws, &["SYNC TEST zebra secret", "SYNC TEST zebra open"], cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "zebra" }), cx); // 1
    tool(&tx, "read_note", json!({ "id_or_slug": ids[0].0.to_string() }), cx); // 2
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    press("agent-pill-1", cx);
    press("agent-step-open-1", cx);
    assert!(at("agent-step-hit-1-1".into(), cx).is_some() && at("agent-step-open-2".into(), cx).is_some());
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[ids[0]], true).unwrap());
    ws.update(cx, |_, cx| cx.notify());
    wait(100, cx);
    assert!(at("agent-step-hit-1-0".into(), cx).is_some() && at("agent-step-hit-1-1".into(), cx).is_none(), "one hit left");
    assert!(at("agent-step-open-2".into(), cx).is_none() && at("agent-step-2".into(), cx).is_some());
    let was = current(&ws, cx);
    let uid = crate::trash_ui::uid_of(ids[0]).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.open_step_note(&uid, &[], Modifiers::none(), window, cx));
    assert_eq!(current(&ws, cx), was);
    // The lock's cut: the words name it nowhere, the closed pill's either.
    ws.update(cx, crate::ai_lock_ui::after_pulled_cut);
    wait(100, cx);
    // All it found locked: not "found nothing", which it didn't.
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[ids[1]], true).unwrap());
    ws.update(cx, |_, cx| cx.notify());
    wait(100, cx);
    assert!(at("agent-step-open-1".into(), cx).is_none() && at("agent-step-none-1".into(), cx).is_none() && at("agent-step-hit-1-0".into(), cx).is_none());
    let steps = ws.read_with(cx, |ws, cx| format!("{:?}", ws.chat.read(cx).steps));
    assert!(!steps.contains("secret") && steps.contains("zebra"), "{steps}");
}

/// What an undo couldn't put back names the note; locked since, not.
#[gpui::test]
fn a_locked_note_isnt_in_an_undos_words(cx: &mut TestAppContext) {
    let _g = guard("locked-undo");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST secret"], cx)[0];
    let tx = send(&ws, cx);
    append(&tx, id, "SYNC TEST one", cx);
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    let entry = crate::ai_journal::journal().entries.last().map(|e| e.id).unwrap();
    press("agent-pill-1", cx);
    press("agent-step-undo-1", cx);
    crate::ai_journal::journal().set_undone(entry, Some("Undone, except SYNC TEST secret, which you changed since".into()), Vec::new());
    ws.update(cx, |_, cx| cx.notify());
    wait(100, cx);
    assert!(at("agent-step-why-1".into(), cx).is_some());
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[id], true).unwrap());
    ws.update(cx, |_, cx| cx.notify());
    wait(100, cx);
    assert!(at("agent-step-1".into(), cx).is_some() && at("agent-step-why-1".into(), cx).is_none());
}

/// What's stored of a turn is what it always was: the tools' names.
#[gpui::test]
fn a_turns_lines_say_only_the_tools(cx: &mut TestAppContext) {
    let _g = guard("not-stored");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST zebra"], cx)[0];
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "zebra" }), cx);
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx);
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps.values().all(|s| s.opens != Opens::Nothing)), "they have something to open");
    let mut stored: Vec<(String, String)> = Vec::new();
    crate::persistence::with_conn(|c| {
        let mut q = c.prepare("SELECT kind, text FROM chat_lines ORDER BY chat_id, seq").unwrap();
        stored = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
    });
    let tools: Vec<&(String, String)> = stored.iter().filter(|l| l.0 == "system").collect();
    assert_eq!(tools, [&("system".to_string(), "\u{2192} search".to_string()), &("system".to_string(), "\u{2192} read_note".to_string())], "{stored:?}");
}

/// The chat showing, saved, shown again from the library.
fn reopen(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> i64 {
    let id = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).expect("saved");
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.show_chat(None, Vec::new(), None);
            assert!(c.steps.is_empty());
            assert!(c.open_chat(id, None, cx));
        })
    });
    wait(700, cx);
    id
}

/// Its steps open what they did, in a chat opened again: in plain words,
/// its change with its Undo; before and after chats sync.
#[gpui::test]
fn steps_open_their_notes_in_a_chat_opened_again(cx: &mut TestAppContext) {
    let _g = guard("opens-again");
    let (ws, cx) = open(cx);
    let ids = notes(&ws, &["SYNC TEST zebra one", "SYNC TEST zebra two"], cx);
    for synced in [false, true] {
        if synced {
            crate::persistence::with_conn(|c| drop(learning_skills_store::chat::migrate_chat_sync(c).unwrap()));
        }
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| assert!(c.new_chat(cx))));
        let tx = send(&ws, cx);
        tool(&tx, "search", json!({ "query": "zebra" }), cx); // 1
        tool(&tx, "read_note", json!({ "id_or_slug": ids[0].0.to_string() }), cx); // 2
        append(&tx, ids[1], "SYNC TEST added", cx); // 3
        tool(&tx, "search", json!({ "query": "qqxxzz" }), cx); // 4
        text(&tx, "Done.", cx);
        ev(&tx, RunEvent::Done, cx);
        wait(700, cx);
        reopen(&ws, cx);
        press("agent-pill-1", cx);
        assert_eq!(rows(cx), [1, 2, 3, 4], "synced: {synced}");
        assert!(at("agent-step-undo-3".into(), cx).is_some(), "its change can still be undone");
        let words = ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps[&2].done.clone());
        assert_eq!(words, "Read a note", "no title is kept");
        for (step, id) in [(2, ids[0]), (3, ids[1])] {
            press(&format!("agent-step-open-{step}"), cx);
            assert_eq!(current(&ws, cx), Some(id));
        }
        assert!(at("agent-step-none-4".into(), cx).is_some(), "found nothing");
        press("agent-step-open-1", cx);
        assert!(at("agent-step-hit-1-0".into(), cx).is_some() && at("agent-step-hit-1-1".into(), cx).is_some());
        press("agent-step-hit-1-0", cx);
        assert!(current(&ws, cx).is_some_and(|id| ids.contains(&id)));
    }
}

/// Locked or deleted while the chat was closed: nothing to click, nothing
/// named; also by a click already on its way. Unlocked: it opens again.
#[gpui::test]
fn a_chat_opened_again_opens_no_locked_or_deleted_note(cx: &mut TestAppContext) {
    let _g = guard("again-locked");
    let (ws, cx) = open(cx);
    let ids = notes(&ws, &["SYNC TEST zebra secret", "SYNC TEST zebra gone"], cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "zebra" }), cx); // 1
    for id in &ids {
        tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx); // 2, 3
    }
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[ids[0]], true).unwrap());
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            sh.library.remove(ids[1]);
            crate::persistence::save_changes(&mut sh.library);
        })
    });
    reopen(&ws, cx);
    press("agent-pill-1", cx);
    assert_eq!(rows(cx), [1, 2, 3]);
    for n in 1..=3 {
        assert!(at(format!("agent-step-open-{n}"), cx).is_none() && at(format!("agent-step-none-{n}"), cx).is_none(), "step {n}");
    }
    let was = current(&ws, cx);
    let uid = crate::trash_ui::uid_of(ids[0]).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.open_step_note(&uid, &[], Modifiers::none(), window, cx));
    assert_eq!(current(&ws, cx), was);
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[ids[0]], false).unwrap());
    ws.update(cx, |_, cx| cx.notify());
    wait(100, cx);
    press("agent-step-open-2", cx);
    assert_eq!(current(&ws, cx), Some(ids[0]));
}

/// A deleted note's number goes to another note: the step doesn't, not in
/// the chat as it is, nor saved again and opened again. The note back
/// under another number is opened again.
#[gpui::test]
fn another_note_with_its_number_isnt_opened(cx: &mut TestAppContext) {
    let _g = guard("number-again");
    let (ws, cx) = open(cx);
    let old = notes(&ws, &["SYNC TEST zebra old"], cx)[0];
    let uid = crate::trash_ui::uid_of(old).unwrap();
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "zebra" }), cx); // 1
    tool(&tx, "read_note", json!({ "id_or_slug": old.0.to_string() }), cx); // 2
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    // The file as after a delete and a sync: its number is another's.
    crate::persistence::with_conn(|c| {
        c.execute("UPDATE cards SET uid = 'another' WHERE id = ?", [old.0 as i64]).unwrap();
    });
    press("agent-pill-1", cx);
    let none = |cx: &mut VisualTestContext| (1..=2).all(|n| at(format!("agent-step-{n}"), cx).is_some() && at(format!("agent-step-open-{n}"), cx).is_none());
    assert!(none(cx), "in the chat as it is");
    // A message more, so its steps are saved again.
    let tx = send(&ws, cx);
    text(&tx, "Yes.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    reopen(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    wait(100, cx);
    press("agent-pill-1", cx);
    assert!(none(cx), "opened again");
    let new = notes(&ws, &["SYNC TEST back"], cx)[0];
    crate::persistence::with_conn(|c| {
        c.execute("UPDATE cards SET uid = ? WHERE id = ?", (&uid, new.0 as i64)).unwrap();
    });
    ws.update(cx, |_, cx| cx.notify());
    wait(100, cx);
    press("agent-step-open-2", cx);
    assert_eq!(current(&ws, cx), Some(new));
}

/// What's kept couldn't be read as the chat was opened: it isn't saved
/// over by the next message.
#[gpui::test]
fn what_couldnt_be_read_isnt_saved_over(cx: &mut TestAppContext) {
    let _g = guard("unread");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST zebra"], cx)[0];
    let tx = send(&ws, cx);
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx); // 1
    text(&tx, "Done.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    let place = |v: &str| {
        crate::persistence::with_conn(|c| {
            assert_eq!(c.execute("UPDATE chat_step_notes SET place = ?", [v]).unwrap(), 1);
        })
    };
    place("unreadable");
    reopen(&ws, cx);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps.is_empty()));
    place("1");
    let tx = send(&ws, cx);
    text(&tx, "Yes.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(700, cx);
    reopen(&ws, cx);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps.contains_key(&1)));
}

/// A turn cut off by a crash: the steps it made still open their notes.
#[gpui::test]
fn a_turn_cut_off_keeps_what_its_steps_open(cx: &mut TestAppContext) {
    let _g = guard("cut-off");
    let (ws, cx) = open(cx);
    let id = notes(&ws, &["SYNC TEST zebra"], cx)[0];
    let tx = send(&ws, cx);
    tool(&tx, "read_note", json!({ "id_or_slug": id.0.to_string() }), cx); // 1
    text(&tx, "Half an ans", cx);
    let chat = ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.save_current_chat(cx);
            c.current_chat.expect("saved")
        })
    });
    assert_eq!(crate::persistence::close_cut_turns(), 1);
    let (lines, uids) = crate::persistence::load_chat_with_uids(chat);
    assert!(matches!(lines.last(), Some(Line::System(t)) if t == crate::chat::CUT_OFF));
    assert_eq!(crate::persistence::load_step_notes(chat, &lines, &uids).unwrap().get(&1).map(|s| s.opens.clone()), Some(Opens::Note(crate::trash_ui::uid_of(id).unwrap().into())));
}

/// How long a chat of 300 turns takes to open and to draw while it's
/// scrolled, as pills and as the last-three look. Run by hand:
/// `cargo test … a_long_chats_speed -- --ignored --nocapture`.
#[gpui::test]
#[ignore = "a measurement, run by hand"]
fn a_long_chats_speed(cx: &mut TestAppContext) {
    let _g = guard("speed");
    let (ws, cx) = open(cx);
    let mut log = Vec::new();
    for i in 0..300 {
        log.push(Line::User(format!("SYNC TEST question {i}")));
        for tool in ["search", "read_note", "read_note", "append_to_note"] {
            log.push(live_steps::stored_line(tool, None));
        }
        log.push(Line::Assistant(format!("SYNC TEST answer {i}.")));
    }
    for round in 0..2 {
        for look in [live_steps::Look::OneLine, live_steps::Look::LastThree] {
            live_steps::set_look(look);
            let t = Instant::now();
            ws.update(cx, |ws, cx| {
                ws.chat.update(cx, |c, cx| {
                    c.show_chat(Some(1), log.clone(), None);
                    cx.notify();
                })
            });
            cx.run_until_parked();
            let opened = t.elapsed();
            let (t, n) = (Instant::now(), 30);
            for i in 0..n {
                ws.update(cx, |ws, cx| {
                    ws.agent_scroll.set_offset(point(px(0.), px(-200. * i as f32)));
                    cx.notify();
                });
                cx.run_until_parked();
            }
            println!("round {round} {look:?}: opens in {opened:?}, a frame in {:?}", t.elapsed() / n);
        }
    }
    // An answer written at its end: a line, then the frames of its glide.
    live_steps::set_look(live_steps::Look::OneLine);
    let tx = send(&ws, cx);
    text(&tx, "SYNC TEST one.\n\n", cx);
    wait(400, cx);
    let (mut spent, mut most, mut n) = (Duration::ZERO, Duration::ZERO, 0);
    for _ in 0..10 {
        ev(&tx, RunEvent::Claude(ClaudeEvent::Delta("SYNC TEST one more line.\n\n".into())), cx);
        for _ in 0..16 {
            cx.executor().advance_clock(Duration::from_millis(16));
            let t = Instant::now();
            cx.run_until_parked();
            if cx.update(|window, cx| window.simulate_next_frame(cx)) > 0 {
                cx.run_until_parked();
                (spent, most, n) = (spent + t.elapsed(), most.max(t.elapsed()), n + 1);
            }
        }
    }
    println!("writing: {n} frames for 10 lines, one in {:?}, the longest {most:?}", spent / n.max(1));
    // Saving it: the chat, then what its 1200 steps open.
    let steps: HashMap<usize, Step> = (0..log.len()).filter_map(|i| Some((i, Step::stored(live_steps::tool_of(&log[i])?, Opens::Note(format!("SYNC-TEST-{i}").as_str().into()))))).collect();
    let (id, uids) = crate::persistence::save_chat_lines(None, "SYNC TEST long", &log, &[], None, &[]).unwrap();
    for round in 0..3 {
        log.push(Line::Assistant(format!("SYNC TEST more {round}.")));
        let t = Instant::now();
        crate::persistence::save_chat_lines(Some(id), "SYNC TEST long", &log, &uids, None, &[]).unwrap();
        let chat = t.elapsed();
        crate::persistence::save_step_notes(id, &uids, &steps);
        println!("saving, round {round}: the chat {chat:?}, its steps {:?} more", t.elapsed() - chat);
    }
}

/// Redo beside Undo: on the grey line and on each row, for what's undone;
/// both while a turn is half undone. Redo all puts every change back.
#[gpui::test]
fn redo_is_there_for_what_is_undone(cx: &mut TestAppContext) {
    let _g = guard("redo");
    let (ws, cx) = open(cx);
    cx.simulate_resize(size(px(1400.), px(900.)));
    let n = many(2, &ws, cx);
    let before: Vec<String> = n.iter().map(|id| md(&ws, *id, cx)).collect();
    added_to(&[n[0], n[1], n[0]], &ws, cx);
    let after: Vec<String> = n.iter().map(|id| md(&ws, *id, cx)).collect();
    let there = |cx: &mut VisualTestContext| (at("agent-pill-undo-1".into(), cx).is_some(), at("agent-pill-redo-1".into(), cx).is_some());
    let now = |cx: &mut VisualTestContext| n.iter().map(|id| md(&ws, *id, cx)).collect::<Vec<_>>();
    assert_eq!(there(cx), (true, false));
    press("agent-pill-1", cx);
    // Its rows open under the line, which stays where it was.
    ws.update(cx, |ws, cx| {
        ws.agent_scroll.scroll_to_bottom();
        cx.notify();
    });
    wait(100, cx);
    press("agent-step-undo-2", cx);
    assert_eq!(there(cx), (true, true), "half undone: both");
    assert!(at("agent-step-redo-2".into(), cx).is_some() && at("agent-step-redo-1".into(), cx).is_none());
    press("agent-pill-undo-1", cx);
    assert_eq!((there(cx), now(cx)), ((false, true), before));
    press("agent-pill-redo-1", cx);
    assert_eq!((there(cx), now(cx)), ((true, false), after.clone()), "all three, the oldest first");
    // The row of the note changed twice, there and back.
    press("agent-step-undo-1", cx);
    press("agent-step-redo-1", cx);
    assert_eq!((there(cx), now(cx)), ((true, false), after));
}

fn ringed(cx: &mut VisualTestContext) -> bool {
    next(cx);
    cx.debug_bounds("agent-pill-ring").is_some()
}

fn next(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// A click opens the line and draws no ring, then or once a key is typed:
/// the keys stay in the field. Tabbed to, it has the ring.
#[gpui::test]
fn a_click_on_the_line_draws_no_ring(cx: &mut TestAppContext) {
    let _g = guard("no-ring");
    let (ws, cx) = open(cx);
    cx.update(|window, _| window.activate_window());
    let id = notes(&ws, &["SYNC TEST A"], cx)[0];
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "a" }), cx);
    append(&tx, id, "SYNC TEST one", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    ws.update_in(cx, |ws, window, cx| ws.agent_keys_to_field(window, cx));
    let field = |cx: &mut VisualTestContext| cx.update(|window, cx| crate::design::text_field::has_keys(&ws.read(cx).agent_field, window, cx));
    press("agent-pill-1", cx);
    assert_eq!(rows(cx).len(), 2, "open");
    assert!(field(cx) && !ringed(cx), "after the click");
    cx.simulate_input("a");
    assert!(!ringed(cx), "after a key");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "a", "typed in the field");
    let focus = ws.read_with(cx, |ws, _| ws.edit_fold_focus.borrow().get(&1).cloned()).expect("its focus");
    cx.update(|window, cx| window.focus(&focus, cx));
    key("tab", cx);
    cx.update(|window, cx| window.focus(&focus, cx));
    assert!(ringed(cx), "from the keyboard");
    press("agent-pill-1", cx);
    assert!(!ringed(cx), "a click takes it away");
}

/// One search and nothing else: its line opens straight to what it found,
/// its words not said again.
#[gpui::test]
fn a_search_alone_opens_to_its_notes(cx: &mut TestAppContext) {
    let _g = guard("alone-found");
    let (ws, cx) = open(cx);
    notes(&ws, &["SYNC TEST A"], cx);
    let tx = send(&ws, cx);
    tool(&tx, "search", json!({ "query": "SYNC TEST A" }), cx);
    text(&tx, "Found it.", cx);
    ev(&tx, RunEvent::Done, cx);
    wait(500, cx);
    press("agent-pill-1", cx);
    assert!(at("agent-step-hit-1-0".into(), cx).is_some(), "the note, at once");
    assert!(at("agent-step-open-1".into(), cx).is_none(), "no second line to open");
}
