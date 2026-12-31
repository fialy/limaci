//! Push-to-talk and the voice commands, in a whole `Workspace` on a
//! temporary library, with fake `claude` runs. The mic is stood in for:
//! what it heard is put in `ptt.text` before ⌥Space is let go.

use super::*;
use crate::agent_panel::{ClaudeEvent, Line};
use crate::chat::RunEvent;
use gpui::{Entity, Focusable, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};

#[test]
fn a_phrase_counts_only_as_the_whole_utterance() {
    let cmd = |id: &'static str, notice: &'static str| Heard::Command { id, notice };
    assert_eq!(heard("Next tab.", Target::Ai), cmd("tab.next", "Next tab"));
    assert_eq!(heard("  volgende TAB ", Target::Note), cmd("tab.next", "Next tab"));
    assert_eq!(heard("New note!", Target::Note), cmd("note.new", "New note"));
    assert_eq!(heard("stop", Target::Ai), cmd("ai.stop", "Stopped"));
    assert_eq!(heard("Overhoor me.", Target::Ai), cmd("study.quiz_voice", "Quiz me out loud"));
    assert_eq!(heard("open the next tab please", Target::Ai), Heard::Text("open the next tab please".into()));
    assert_eq!(heard("a new note about trees", Target::Note), Heard::Text("a new note about trees".into()));
    assert_eq!(heard("   ", Target::Note), Heard::Nothing);
}

#[test]
fn undo_is_a_command_only_when_dictating_into_the_note() {
    assert_eq!(heard("Undo.", Target::Note), Heard::Undo);
    assert_eq!(heard("ongedaan maken", Target::Note), Heard::Undo);
    assert_eq!(heard("undo", Target::Ai), Heard::Text("undo".into()), "to the AI it's a word");
}

#[test]
fn every_phrase_runs_a_command_there_is() {
    for (phrase, id, _) in PHRASES {
        assert!(crate::app::commands::check(id, &serde_json::json!({}), crate::app::commands::By::User).is_ok(), "{phrase} → {id}");
        assert_eq!(plain(phrase), *phrase, "{phrase} is written plain");
    }
}

fn guard(name: &str) -> impl Sized {
    crate::persistence::held_test_dir(&format!("ptt-{name}"))
}

/// A window with a note open, its first block "Hello", the caret at its
/// end and the editor focused.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| {
        let id = ws.lib(cx).roots()[0];
        ws.open(id, window, cx);
        ws.editor.update(cx, |ed, cx| {
            let mut blocks = learning_skills_core::format::markdown::from_markdown("Hello");
            blocks[0].id = learning_skills_core::BlockId(7);
            ed.set_blocks(blocks, cx);
            ed.core.sel = Some(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: learning_skills_core::BlockId(7), offset: 5 }));
        });
        let f = ws.editor.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cx.run_until_parked();
    (ws, cx)
}

fn first_block(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[0].text.text.clone())
}

fn prompts(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.clone())
}

/// Hold ⌥Space, "say" `words`, let go.
fn talk(cx: &mut VisualTestContext, ws: &Entity<Workspace>, words: &str) {
    cx.simulate_keystrokes("alt-space");
    ws.update(cx, |ws, _| ws.ptt.text = words.to_string());
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("space").unwrap() });
    cx.run_until_parked();
}

#[gpui::test]
fn alt_space_held_opens_the_mic_and_never_types_into_the_note(cx: &mut TestAppContext) {
    let _guard = guard("hold");
    let (ws, cx) = open(cx);
    cx.simulate_keystrokes("alt-space");
    assert!(ws.read_with(cx, |ws, _| ws.ptt.on), "held: the mic is on");
    ws.update(cx, |ws, _| ws.ptt.text = "words so far".into());
    cx.simulate_keystrokes("alt-space");
    assert!(ws.read_with(cx, |ws, _| ws.ptt.on && ws.ptt.text == "words so far"), "a key repeat changes nothing: the words heard stay");
    ws.update(cx, |ws, _| ws.ptt.text.clear());
    assert_eq!(first_block(&ws, cx), "Hello", "no space, no non-breaking space");
    // Another key let go doesn't end it.
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("a").unwrap() });
    assert!(ws.read_with(cx, |ws, _| ws.ptt.on));
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("space").unwrap() });
    cx.run_until_parked();
    assert!(!ws.read_with(cx, |ws, _| ws.ptt.on), "let go: off");
    assert_eq!(first_block(&ws, cx), "Hello");
    assert!(prompts(&ws, cx).is_empty(), "nothing heard, nothing sent");
}

#[gpui::test]
fn to_the_ai_it_is_a_message(cx: &mut TestAppContext) {
    let _guard = guard("ai");
    let (ws, cx) = open(cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    talk(cx, &ws, "what is a b-tree");
    assert!(prompts(&ws, cx).last().is_some_and(|p| p.contains("what is a b-tree") && !p.contains("out loud")), "sent as it was said");
    assert!(ws.read_with(cx, |ws, cx| matches!(ws.chat.read(cx).agent_log.iter().rev().nth(1), Some(Line::User(u)) if u == "what is a b-tree")));
    assert!(ws.read_with(cx, |ws, _| ws.agent_open), "the AI panel shows");
    assert_eq!(first_block(&ws, cx), "Hello", "not in the note");
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("A tree.".into()))).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn into_the_note_as_typed_and_undo_takes_it_out(cx: &mut TestAppContext) {
    let _guard = guard("note");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(TARGET_KEY, "note");
    talk(cx, &ws, "world");
    assert_eq!(first_block(&ws, cx), "Hello world", "at the caret, a space before it");
    talk(cx, &ws, "and more.");
    assert_eq!(first_block(&ws, cx), "Hello world and more.");
    talk(cx, &ws, "Undo.");
    assert_eq!(first_block(&ws, cx), "Hello world", "one dictation is one undo step");
    assert!(prompts(&ws, cx).is_empty(), "no AI");
}

#[gpui::test]
fn a_command_runs_here_and_says_so(cx: &mut TestAppContext) {
    let _guard = guard("command");
    let (ws, cx) = open(cx);
    let notes = ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    talk(cx, &ws, "New note.");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).len()), notes + 1, "a note was made");
    assert!(prompts(&ws, cx).is_empty(), "nothing went to the AI");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text()), Some("New note".to_string()));
}

#[gpui::test]
fn stop_ends_a_quiz(cx: &mut TestAppContext) {
    let _guard = guard("stop");
    let (ws, cx) = open(cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    ws.update(cx, |ws, cx| ws.start_quiz(cx));
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("What is a B-tree?".into()))).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    talk(cx, &ws, "Stop.");
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).quiz.is_none()));
}

#[gpui::test]
fn a_mic_that_is_on_is_always_shown(cx: &mut TestAppContext) {
    let _guard = guard("pill");
    let (ws, cx) = open(cx);
    let label = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| pill_label(ws, cx));
    assert_eq!(label(&ws, cx), None);
    assert!(cx.debug_bounds("mic-pill").is_none());
    crate::persistence::write_meta(TARGET_KEY, "note");
    cx.simulate_keystrokes("alt-space");
    cx.run_until_parked();
    assert_eq!(label(&ws, cx).as_deref(), Some("Dictating\u{2026}"));
    assert!(cx.debug_bounds("mic-pill").is_some(), "drawn");
    ws.update(cx, |ws, _| ws.ptt.text = "hello there".into());
    assert_eq!(label(&ws, cx).as_deref(), Some("Dictating\u{2026} hello there"));
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("space").unwrap() });
    cx.run_until_parked();
    crate::persistence::write_meta(TARGET_KEY, "ai");
    cx.simulate_keystrokes("alt-space");
    assert_eq!(label(&ws, cx).as_deref(), Some("Listening for the assistant\u{2026}"));
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("space").unwrap() });
    cx.run_until_parked();
    // The quiz's mic too.
    ws.update(cx, |ws, _| ws.quiz_ear.on = true);
    assert_eq!(label(&ws, cx).as_deref(), Some("Listening for your answer\u{2026}"));
}

/// Settings, More AI settings decides where ⌥Space goes, and it's remembered.
#[gpui::test]
fn the_setting_says_where_push_to_talk_goes(cx: &mut TestAppContext) {
    let _guard = guard("switch");
    let (ws, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::AiMore), window, cx));
    cx.run_until_parked();
    assert_eq!(target(), Target::Ai, "to the AI at first");
    for (pick, want) in [("ptt-target-note", Target::Note), ("ptt-target-ai", Target::Ai)] {
        crate::settings_overlay::tests::pick(cx, "ptt-target", pick);
        assert_eq!(target(), want);
    }
}

/// Whisper's last words come seconds after letting go: the next
/// push-to-talk can begin before them, and each keeps its own words.
#[gpui::test]
fn the_next_one_can_begin_before_the_last_words_are_in(cx: &mut TestAppContext) {
    let _guard = guard("late");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(TARGET_KEY, "note");
    let said = |text: &str| learning_skills_speech::Transcript { text: text.into(), is_final: true };
    ws.update_in(cx, |ws, window, cx| {
        ws.push_to_talk(window, cx);
        let first = ws.ptt.id;
        // Let go, its recognizer still busy with the end.
        ws.ptt.released = true;
        ws.ptt.place = ws.ptt_place(cx);
        ws.push_to_talk(window, cx);
        let second = ws.ptt.id;
        assert!(second != first && ws.ptt.on && !ws.ptt.released, "it listens again");
        ws.ptt.text = "and".into();
        assert!(!ws.ptt_transcript(first, said("one"), window, cx));
        assert!(ws.ptt.on && ws.ptt.text == "and", "the second goes on");
        // The first one's timer.
        ws.ptt_ended(first, window, cx);
        assert!(ws.ptt.on);
        ws.ptt.released = true;
        ws.ptt.place = ws.ptt_place(cx);
        ws.ptt_ended(first, window, cx);
        assert!(ws.ptt.on, "nor when the second is let go");
        ws.ptt_transcript(second, said("and two"), window, cx);
        assert!(!ws.ptt.on);
    });
    cx.run_until_parked();
    assert_eq!(first_block(&ws, cx), "Hello one and two");
}

/// With Dictation off nothing is heard: said in the chat, and over the
/// note while the panel is closed.
#[gpui::test]
fn dictation_off_is_said(cx: &mut TestAppContext) {
    let _guard = guard("dictation-off");
    let (ws, cx) = open(cx);
    let off = learning_skills_speech::Transcript { text: "(recognition error: Uit [kLSRErrorDomain 201])".into(), is_final: true };
    let why = crate::chat_lines::HELD_DICTATION_OFF;
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = false;
        ws.push_to_talk(window, cx);
        ws.ptt.released = true;
        ws.ptt.place = ws.ptt_place(cx);
        let id = ws.ptt.id;
        assert!(!ws.ptt_transcript(id, off, window, cx));
        assert!(!ws.ptt.on);
    });
    cx.run_until_parked();
    assert_eq!(first_block(&ws, cx), "Hello");
    ws.read_with(cx, |ws, cx| {
        assert_eq!(ws.chat.read(cx).agent_log.last(), Some(&Line::System(why.into())));
        assert_eq!(ws.editor.read(cx).notice.as_deref(), Some(why));
    });
}

/// The last words of one let go in another note, or while something was
/// typed for the AI: neither is touched.
#[gpui::test]
fn late_words_change_nothing_else(cx: &mut TestAppContext) {
    let _guard = guard("elsewhere");
    let (ws, cx) = open(cx);
    crate::persistence::write_meta(TARGET_KEY, "note");
    let said = |text: &str| learning_skills_speech::Transcript { text: text.into(), is_final: true };
    let start = |ws: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<Workspace>| {
        ws.push_to_talk(window, cx);
        ws.ptt.released = true;
        ws.ptt.place = ws.ptt_place(cx);
        ws.ptt.id
    };
    // Selected meanwhile: the words go after it.
    ws.update_in(cx, |ws, window, cx| {
        let id = start(ws, window, cx);
        ws.editor.update(cx, |ed, _| ed.core.sel.as_mut().unwrap().anchor.offset = 0);
        ws.ptt_transcript(id, said("world"), window, cx);
    });
    assert_eq!(first_block(&ws, cx), "Hello world");
    // Another note opened meanwhile.
    ws.update_in(cx, |ws, window, cx| {
        let id = start(ws, window, cx);
        ws.ptt.place.0 = None;
        ws.ptt_transcript(id, said("elsewhere"), window, cx);
    });
    assert_eq!(first_block(&ws, cx), "Hello world");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("elsewhere"));
    // To the AI, with something typed there.
    crate::persistence::write_meta(TARGET_KEY, "ai");
    let (_tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    ws.update_in(cx, |ws, window, cx| {
        let id = start(ws, window, cx);
        ws.set_agent_text("a draft", cx);
        ws.ptt_transcript(id, said("what is this"), window, cx);
        assert_eq!(ws.agent_text(cx), "a draft");
    });
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().any(|l| matches!(l, Line::User(u) if u == "what is this"))));
}
