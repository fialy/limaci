//! The pane where a recording's words are checked. Nothing sounds, no
//! model is loaded and Claude is never asked: all three are stand-ins.

use super::*;
use crate::clip::tests::{ONE, TWO, sel, setup, sounding, wait};
use crate::recording::tests::click;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
// `super`'s `gpui::*` has a `test` of its own.
use core::prelude::v1::test;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Mutex;

/// What Whisper "hears" next. Per file: the hearing has its own thread.
static HEARS: Mutex<Vec<Result<Option<Vec<HeardWord>>, SpeechError>>> = Mutex::new(Vec::new());
static LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    static ON: Cell<bool> = const { Cell::new(super::GET_FEEDBACK) };
    static RATES: RefCell<Vec<(f32, f32)>> = const { RefCell::new(Vec::new()) };
}

pub fn get_feedback_on() -> bool {
    ON.get()
}

/// The switch on, until this is dropped.
pub(crate) struct On;

pub(crate) fn on() -> On {
    ON.set(true);
    On
}

impl Drop for On {
    fn drop(&mut self) {
        ON.set(super::GET_FEEDBACK);
    }
}

pub fn sound(path: &Path, at: f32, rate: f32) -> Result<Box<dyn Sound>, String> {
    RATES.with_borrow_mut(|r| r.push((at, rate)));
    crate::clip::tests::sound(path, at)
}

pub fn transcribe(_: &Path, _: &str, stop: &AtomicBool, part: &mut dyn FnMut(f32)) -> Result<Option<Vec<HeardWord>>, SpeechError> {
    part(0.5);
    let next = HEARS.lock().unwrap().pop();
    match next {
        Some(r) => r,
        // Nothing to say yet: it runs until it's stopped.
        None => {
            while !stop.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(None)
        }
    }
}

const TEXT: &str = "Nou, zij hebt:0.4 een groot:0.7 tuin";

fn hears(r: Result<Option<Vec<HeardWord>>, SpeechError>) {
    HEARS.lock().unwrap().insert(0, r);
}

fn words() -> Vec<HeardWord> {
    crate::said::tests::words(TEXT).into_iter().map(|w| w.heard).collect()
}

/// Its hearing is on a real thread: wait for what it tells.
fn settle(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.executor().allow_parking();
    for _ in 0..400 {
        cx.run_until_parked();
        let done = pane(ws, cx).read_with(cx, |s, _| !matches!(s.state, Words::Hearing(p) if p < 0.5 || !HEARS.lock().unwrap().is_empty()) && !matches!(s.state, Words::Hearing(0.)));
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(30));
    cx.run_until_parked();
}

fn pane(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<Said> {
    ws.read_with(cx, |ws, _| ws.said.as_ref().expect("the pane").said.clone())
}

fn ask_for(b: BlockId, ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(sel("audio-pill", b)).unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    click("ctx-clip-feedback", cx);
    settle(ws, cx);
}

fn there(name: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(name).is_some()
}

fn type_over(text: &str, ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let field = pane(ws, cx).read_with(cx, |s, _| s.edit.as_ref().expect("a word is open").field.clone());
    field.update(cx, |f, cx| f.set_text(text, cx));
    cx.run_until_parked();
}

fn text(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    pane(ws, cx).read_with(cx, |s, _| said::sent_text(&s.words))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.11
}

macro_rules! begin {
    ($name:literal, $cx:ident => $ws:ident, $note:ident, $vcx:ident) => {
        let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        HEARS.lock().unwrap().clear();
        RATES.with_borrow_mut(Vec::clear);
        let _on = on();
        let (_g, $ws, $note, $vcx) = setup($name, $cx);
        $vcx.simulate_resize(size(px(1500.), px(900.)));
        $vcx.run_until_parked();
    };
}

#[gpui::test]
fn a_word_is_heard_changed_and_put_back(cx: &mut TestAppContext) {
    begin!("said-word", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    assert!(there("said-pane", cx) && there("said-marked-2", cx) && there("said-marked-4", cx) && !there("said-marked-1", cx));
    // Marked and right: the button says so, and the mark goes.
    click("said-word-2", cx);
    assert!(near(sounding()[0].1, 2. - AROUND), "{:?}", sounding());
    wait(0.9, cx);
    assert!(sounding().is_empty(), "only that word");
    click("said-save", cx);
    assert!(!there("said-marked-2", cx) && !there("said-card", cx));
    // Several words, then none, then as it was.
    click("said-word-4", cx);
    type_over("grote nee groot", &ws, cx);
    click("said-save", cx);
    assert_eq!(text(&ws, cx), "Nou, zij hebt een grote nee groot tuin");
    click("said-word-5", cx);
    type_over("", &ws, cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&ws, cx), "Nou, zij hebt een grote nee groot");
    click("said-word-4", cx);
    click("said-back", cx);
    assert_eq!(text(&ws, cx), "Nou, zij hebt een groot [?]", "back, and marked again");
    // Escape changes nothing, and the note has the keys.
    click("said-word-1", cx);
    type_over("wij", &ws, cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(text(&ws, cx), "Nou, zij hebt een groot [?]");
    assert!(cx.update(|window, cx| ws.read(cx).editor.read(cx).focus.is_focused(window)));
}

#[gpui::test]
fn listen_along_lights_each_word_and_slower_is_slower(cx: &mut TestAppContext) {
    begin!("said-along", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-listen", cx);
    wait(1.2, cx);
    assert!(there("said-spoken-1", cx) && !there("said-spoken-0", cx));
    click("said-slower", cx);
    let last = RATES.with_borrow(|r| *r.last().unwrap());
    assert!(near(last.0, 1.2) && last.1 == SLOW, "{last:?}: it goes on from there");
    // Pause, a word, and on from the pause.
    click("said-listen", cx);
    assert!(sounding().is_empty());
    click("said-word-4", cx);
    click("said-listen", cx);
    assert!(near(sounding()[0].1, 1.2) && sounding().len() == 1, "{:?}", sounding());
}

#[gpui::test]
fn one_thing_sounds_at_a_time(cx: &mut TestAppContext) {
    begin!("said-one-sound", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click(sel("audio-play", TWO), cx);
    click("said-listen", cx);
    assert_eq!(sounding().len(), 1, "the note's stops");
    click(sel("audio-play", TWO), cx);
    assert_eq!(sounding().len(), 1, "the pane's stops");
    click("said-listen", cx);
    ws.update(cx, |ws, cx| ws.pause_clips(cx));
    assert!(sounding().is_empty(), "the microphone's turn");
    click("said-listen", cx);
    click("said-close", cx);
    assert!(sounding().is_empty() && !there("said-pane", cx));
}

#[gpui::test]
fn what_was_changed_is_kept_while_the_app_runs(cx: &mut TestAppContext) {
    begin!("said-kept", cx => ws, note, cx);
    hears(Ok(Some(words())));
    hears(Ok(Some(Vec::new())));
    ask_for(ONE, &ws, cx);
    click("said-word-4", cx);
    type_over("grote", &ws, cx);
    click("said-save", cx);
    ask_for(TWO, &ws, cx);
    assert!(there("said-not", cx), "no words in the other one");
    ask_for(ONE, &ws, cx);
    assert_eq!(text(&ws, cx), "Nou, zij hebt [?] een grote tuin");
    // Another note: gone, and back with its own.
    let other = crate::recording::tests::note(&ws, "b", cx);
    assert_ne!(other, note);
    assert!(!there("said-pane", cx));
    cx.update(|window, cx| ws.update(cx, |ws, cx| ws.open(note, window, cx)));
    assert!(there("said-pane", cx));
}

#[gpui::test]
fn no_model_is_said_and_a_hearing_can_be_stopped(cx: &mut TestAppContext) {
    begin!("said-none", cx => ws, _note, cx);
    hears(Err(SpeechError::NoModel));
    ask_for(ONE, &ws, cx);
    let why = |cx: &mut VisualTestContext| pane(&ws, cx).read_with(cx, |s, _| match &s.state {
        Words::Not(w) => w.clone(),
        _ => String::new(),
    });
    let said = why(cx);
    assert!(said.contains("ggml-large-v3-turbo.bin") && said.contains("whisper"), "{said}");
    click("said-retry", cx);
    settle(&ws, cx);
    assert!(there("said-hearing", cx));
    let stop = pane(&ws, cx).read_with(cx, |s, _| s.stop.clone());
    click("said-cancel", cx);
    assert!(stop.load(SeqCst) && there("said-not", cx));
    hears(Ok(Some(words())));
    click("said-retry", cx);
    settle(&ws, cx);
    assert!(there("said-word-0", cx));
}

fn asked(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    pane(ws, cx).read_with(cx, |s, _| s.asked.len())
}

fn reply(r: Result<&str, &str>, ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let tx = pane(ws, cx).read_with(cx, |s, _| s.asked.last().unwrap().1.clone());
    tx.try_send(r.map(String::from).map_err(String::from)).unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn claude_gets_the_words_and_its_quotes_play(cx: &mut TestAppContext) {
    begin!("said-send", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-word-4", cx);
    click("said-save", cx);
    click("said-send", cx);
    let (sent, shown) = pane(&ws, cx).read_with(cx, |s, _| (s.asked[0].0.clone(), s.sent.clone()));
    assert!(sent.starts_with(said::ASK) && sent.contains("\nNou, zij hebt [?] een groot tuin\n"), "{sent}");
    assert!(sent.contains("# a\n"), "the note: {sent}");
    assert!(shown.contains(said::RULES) && shown.ends_with(&sent), "all of it can be read");
    assert!(there("said-waiting", cx) && !there("said-send", cx));
    reply(Ok(r#"{"right":[{"point":"A garden.","quote":"een groot tuin"}],"wrong":[],"left_out":[{"point":"The roof."}],"mistakes":[{"said":"zij hebt","say":"zij heeft","why":"w"},{"said":"zij heeft een tuin","say":"s","why":"w"}]}"#), &ws, cx);
    assert!(there("said-right-0", cx) && there("said-mistake-0", cx));
    assert!(!there("said-mistake-1", cx) && there("said-mistake-1-not", cx), "never said: no button, no quote");
    click("said-mistake-0", cx);
    assert!(near(sounding()[0].1, 1. - AROUND), "{:?}", sounding());
    wait(1.9, cx);
    assert!(sounding().is_empty());
    click("said-to-words", cx);
    assert_eq!(text(&ws, cx), "Nou, zij hebt [?] een groot tuin");
    click("said-feedback", cx);
    click("said-sent", cx);
    assert!(there("said-right-0", cx) && there("said-sent-text", cx));
}

#[gpui::test]
fn an_answer_doesnt_cover_a_word_being_changed(cx: &mut TestAppContext) {
    begin!("said-late", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-send", cx);
    click("said-word-1", cx);
    reply(Ok("{\"right\":[]}"), &ws, cx);
    assert!(there("said-card", cx) && there("said-feedback", cx));
}

#[gpui::test]
fn a_locked_note_and_another_assistant_send_nothing(cx: &mut TestAppContext) {
    begin!("said-locked", cx => ws, note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Ollama));
    click("said-send", cx);
    assert!(there("said-trouble", cx) && asked(&ws, cx) == 0);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Claude));
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[note], true).unwrap());
    click("said-send", cx);
    assert!(there("said-trouble", cx) && asked(&ws, cx) == 0);
    let why = pane(&ws, cx).read_with(cx, |s, _| matches!(&s.ask, Ask::Failed(w) if w == LOCKED));
    assert!(why);
}

#[gpui::test]
fn stop_and_a_failure_leave_the_words(cx: &mut TestAppContext) {
    begin!("said-stop", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-send", cx);
    assert!(ws.update(cx, |ws, cx| ws.stop_ai(cx)), "Stop AI stops it too");
    assert!(there("said-send", cx));
    click("said-send", cx);
    reply(Err("The AI helper took too long to answer."), &ws, cx);
    assert!(there("said-trouble", cx) && there("said-send", cx) && there("said-word-0", cx));
}

#[gpui::test]
fn what_is_typed_goes_along_without_save_word(cx: &mut TestAppContext) {
    begin!("said-typed", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-word-2", cx);
    type_over("heb", &ws, cx);
    click("said-word-1", cx);
    assert_eq!(text(&ws, cx), "Nou, zij heb een groot [?] tuin", "another word pressed");
    type_over("wij", &ws, cx);
    click("said-send", cx);
    let sent = pane(&ws, cx).read_with(cx, |s, _| s.asked[0].0.clone());
    assert!(sent.contains("\nNou, wij heb een groot [?] tuin\n"), "{sent}");
}

#[gpui::test]
fn a_recording_that_was_deleted_has_no_pane(cx: &mut TestAppContext) {
    begin!("said-gone", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-listen", cx);
    crate::recording::tests::edit(&ws, cx, |c| {
        c.sel = Some(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: ONE, offset: 0 }));
        c.backspace();
    });
    cx.run_until_parked();
    assert!(!there("said-pane", cx) && sounding().is_empty());
}

#[gpui::test]
fn its_in_one_window_at_a_time(cx: &mut TestAppContext) {
    let mut second = cx.clone();
    begin!("said-windows", cx => a, note, acx);
    let (b, bcx) = crate::recording::tests::open(&mut second);
    bcx.simulate_resize(size(px(1500.), px(900.)));
    bcx.update(|window, cx| b.update(cx, |ws, cx| ws.open(note, window, cx)));
    bcx.run_until_parked();
    hears(Ok(Some(words())));
    ask_for(ONE, &a, acx);
    ask_for(ONE, &b, bcx);
    assert!(there("said-pane", bcx) && !there("said-pane", acx));
    click("said-send", bcx);
    assert_eq!(asked(&b, bcx), 1, "once");
    click("said-listen", bcx);
    a.update(acx, |_, cx| cx.notify());
    acx.run_until_parked();
    assert_eq!(sounding().len(), 1, "the other window drawing doesn't stop it");
    click("said-close", bcx);
    assert!(!there("said-pane", bcx) && !there("said-pane", acx));
}

/// The keys go from field to field, never to the note on the way.
#[gpui::test]
fn typing_in_the_next_word_never_reaches_the_note(cx: &mut TestAppContext) {
    begin!("said-keys", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    let doc = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone());
    let before = doc(cx);
    click("said-word-2", cx);
    click("said-word-4", cx);
    cx.simulate_input("grote");
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&ws, cx), "Nou, zij hebt [?] een grote tuin");
    assert_eq!(doc(cx), before);
}

#[gpui::test]
fn what_is_typed_stays_when_another_recording_is_asked_for(cx: &mut TestAppContext) {
    begin!("said-typed-other", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-word-4", cx);
    type_over("grote", &ws, cx);
    ask_for(TWO, &ws, cx);
    ask_for(ONE, &ws, cx);
    assert_eq!(text(&ws, cx), "Nou, zij hebt [?] een grote tuin");
    click("said-word-1", cx);
    type_over("wij", &ws, cx);
    ask_for(ONE, &ws, cx);
    assert_eq!(text(&ws, cx), "Nou, wij hebt [?] een grote tuin");
}

/// In the block that tries share, each number's menu has it too; also
/// while another of them records, which goes on.
#[gpui::test]
fn it_opens_from_a_try_in_its_block(cx: &mut TestAppContext) {
    begin!("said-try", cx => ws, _note, cx);
    crate::recording::tests::edit(&ws, cx, |core| {
        for (id, n) in [(ONE, 1), (TWO, 2)] {
            core.doc.blocks.iter_mut().find(|b| b.id == id).unwrap().text = learning_skills_core::RichText::plain(format!("Rivers \u{b7} try {n}"));
        }
        core.touch();
    });
    assert!(there(sel("tries", ONE), cx) && !there(sel("tries", TWO), cx), "one block");
    let menu = |b: BlockId, cx: &mut VisualTestContext| {
        let at = cx.debug_bounds(sel("try", b)).unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    };
    let of = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| pane(ws, cx).read_with(cx, |s, _| s.name.clone());
    hears(Ok(Some(words())));
    menu(TWO, cx);
    click("ctx-clip-feedback", cx);
    settle(&ws, cx);
    assert!(there("said-pane", cx) && there("said-word-4", cx));
    assert!(of(&ws, cx).contains("try 2"), "{}", of(&ws, cx));
    // Try 2 is recorded again: try 1's Play is off, its feedback isn't.
    ws.update(cx, |ws, cx| ws.audio_action(&crate::editor::render::AudioAction::RecordAgain(TWO), cx));
    cx.run_until_parked();
    let runs = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.recording_in(ws.current, cx));
    assert_eq!(runs(&ws, cx), Some(TWO));
    menu(ONE, cx);
    click("ctx-clip-play", cx);
    assert!(sounding().is_empty(), "nothing plays into it");
    hears(Ok(Some(words())));
    click("ctx-clip-feedback", cx);
    settle(&ws, cx);
    assert!(of(&ws, cx).contains("try 1") && there("said-word-4", cx));
    assert_eq!(runs(&ws, cx), Some(TWO), "it still records");
    click(crate::recording::tests::stop(TWO), cx);
    assert_eq!(runs(&ws, cx), None);
}

/// Parked: as the app is now, nothing leads to the pane.
#[gpui::test]
fn parked_there_is_no_way_in(cx: &mut TestAppContext) {
    begin!("said-parked", cx => ws, _note, cx);
    // As the app is now.
    ON.set(super::GET_FEEDBACK);
    assert!(!get_feedback_on());
    // The recording's menu, by a right-click and by its button.
    let at = cx.debug_bounds(sel("audio-pill", ONE)).unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert!(there("ctx-clip-play", cx) && !there("ctx-clip-feedback", cx));
    cx.simulate_keystrokes("escape");
    click(sel("audio-more", ONE), cx);
    assert!(there("ctx-clip-play", cx) && !there("ctx-clip-feedback", cx));
    cx.simulate_keystrokes("escape");
    // What the menu sent does nothing, whoever sends it.
    ws.update(cx, |ws, cx| ws.audio_action(&crate::editor::render::AudioAction::Feedback(ONE), cx));
    cx.run_until_parked();
    assert!(!there("said-pane", cx));
    ws.read_with(cx, |ws, cx| assert!(ws.said.is_none() && ws.sh(cx).said.is_empty()));
}

/// Its name is in no command, for a person or the AI, no shortcut, no menu
/// of the menu bar and no "/" item. (Send Feedback… is another thing.)
#[test]
fn parked_nothing_names_it() {
    let names = |s: &str| s.to_lowercase().contains("get feedback") || s.contains(TITLE);
    for c in crate::app::commands::COMMANDS {
        assert!(!names(c.title) && !names(&crate::app::commands::describe(c).to_string()), "{}", c.id);
    }
    for (what, text) in [
        ("menus", include_str!("main.rs")),
        ("the / menu", include_str!("editor/slash.rs")),
        ("shortcuts", include_str!("shortcuts.rs")),
        ("the AI's tools", include_str!("ai_tools.rs")),
        ("Settings", include_str!("settings_overlay.rs")),
        ("Settings, AI", include_str!("settings_ai.rs")),
        ("the YouTube window", include_str!("video_window.rs")),
        ("tries", include_str!("editor/tries_block.rs")),
        ("tries, drawn", include_str!("tries_strip.rs")),
        ("a recording", include_str!("editor/clip_block.rs")),
        ("the tools' words", include_str!("tool_words.json")),
        ("what the AI is told", include_str!("app.rs")),
    ] {
        assert!(!names(text), "{what}");
    }
}

/// What was changed in a recording's words stays as it was while the switch
/// is off and the recording is played, named and written around.
#[gpui::test]
fn parked_kept_words_stay(cx: &mut TestAppContext) {
    begin!("said-parked-kept", cx => ws, _note, cx);
    hears(Ok(Some(words())));
    ask_for(ONE, &ws, cx);
    click("said-word-4", cx);
    type_over("grote", &ws, cx);
    click("said-save", cx);
    let kept = text(&ws, cx);
    click("said-close", cx);
    // As the app is now.
    ON.set(super::GET_FEEDBACK);
    click(sel("audio-play", ONE), cx);
    assert_eq!(sounding().len(), 1);
    wait(1., cx);
    crate::recording::tests::edit(&ws, cx, |core| {
        core.doc.blocks[0].text = learning_skills_core::RichText::plain("Written above it");
        core.doc.blocks.iter_mut().find(|b| b.id == ONE).unwrap().text = learning_skills_core::RichText::plain("Rivers");
        core.touch();
    });
    crate::recording::tests::flush(&ws, cx);
    assert!(!there("said-pane", cx));
    let _on = on();
    ask_for(ONE, &ws, cx);
    assert_eq!(text(&ws, cx), kept);
}
