//! The composer's one-click recording. No test touches the microphone:
//! `mic::start` refuses in tests, and `dictate` is given words instead.

use crate::app::Workspace;
use crate::agent_panel::Line;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use learning_skills_speech::Transcript;

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    ws.update_in(cx, |ws, window, cx| {
        if !ws.agent_open {
            ws.toggle_agent(window, cx);
        }
    });
    cx.run_until_parked();
    (ws, cx)
}

/// Recording, as after a click; what it hears is sent on the channel.
fn record(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> async_channel::Sender<Transcript> {
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.dictate(None, rx, cx);
        ws.agent_keys_to_field(window, cx);
    });
    cx.run_until_parked();
    tx
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).expect("drawn").center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn on(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, _| ws.dictation.is_some())
}

/// The last line in the chat says `words`.
fn told(words: &str, ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let last = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.last().cloned());
    matches!(last, Some(Line::System(t)) if t == words)
}

fn text(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_text(cx))
}

fn said(text: &str, is_final: bool) -> Transcript {
    Transcript { text: text.into(), is_final }
}

fn clear_log(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.agent_log.clear()));
}

/// One click asks for the microphone.
#[gpui::test]
fn a_click_starts_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-click");
    let (ws, cx) = open(cx);
    // (With an AI chosen, it turns Live on: `live_button`.)
    ws.update(cx, |ws, cx| ws.switch_provider_to(crate::app::Provider::Nobody, cx));
    cx.run_until_parked();
    crate::mic::LAST_ENGINE.with(|l| l.set(None));
    click("agent-mic", cx);
    assert!(crate::mic::LAST_ENGINE.with(|l| l.get()).is_some());
}

/// It stays on wherever the pointer goes, with the field where it was and
/// the words coming in it; a click stops it.
#[gpui::test]
fn it_records_until_a_click_stops_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-until");
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, cx| ws.set_agent_text("SYNC TEST typed", cx));
    cx.run_until_parked();
    let places = |cx: &mut VisualTestContext| ["agent-composer", "agent-field-box", "agent-mic"].map(|s| cx.debug_bounds(s).expect("drawn"));
    let before = places(cx);
    let tx = record(&ws, cx);
    assert_eq!(places(cx), before, "nothing moves");
    tx.try_send(said("and said", false)).unwrap();
    let mic = cx.debug_bounds("agent-mic").unwrap().center();
    cx.simulate_mouse_move(mic, None, Modifiers::none());
    cx.simulate_mouse_move(gpui::point(gpui::px(5.), gpui::px(300.)), None, Modifiers::none());
    cx.run_until_parked();
    assert!(on(&ws, cx), "the pointer left the button: still on");
    assert_eq!(text(&ws, cx), "SYNC TEST typed and said", "as it's said");
    click("agent-mic", cx);
    assert!(!on(&ws, cx));
    tx.try_send(said("and said so", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST typed and said so");
}

/// Return sends it with its last words, once; the panel closed, the
/// microphone is off.
#[gpui::test]
fn return_and_a_closed_panel_stop_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-keys");
    let (ws, cx) = open(cx);
    let tx = record(&ws, cx);
    tx.try_send(said("SYNC TEST half", false)).unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!on(&ws, cx));
    assert!(ws.read_with(cx, |ws, _| ws.dictations.send), "waits for the last words");
    ws.update(cx, |ws, _| ws.dictations.send = false);
    drop(tx);
    cx.run_until_parked();

    let _tx = record(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.toggle_agent(window, cx));
    assert!(!on(&ws, cx));
}

/// In a spoken quiz the quiz's own ear waits while you record, and while
/// what you recorded isn't sent yet.
#[gpui::test]
fn a_quiz_doesnt_take_the_mic_back(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-quiz");
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.quiz = Some(crate::quiz::Quiz::new("sync-test".into(), "SYNC TEST".into(), None))));
    let tick = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| ws.quiz_tick(cx));
        ws.read_with(cx, |ws, _| ws.quiz_ear.on)
    };
    let tx = record(&ws, cx);
    assert!(!tick(cx), "not while you record");
    tx.try_send(said("SYNC TEST answer", true)).unwrap();
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.dictation.is_none()));
    assert!(!tick(cx), "nor over what you said");
    assert_eq!(text(&ws, cx), "SYNC TEST answer");
    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    assert!(tick(cx), "then it listens again");

    // Typed, then recorded after it: the same.
    ws.update(cx, |ws, cx| {
        ws.quiz_ear.close();
        ws.set_agent_text("SYNC TEST typed", cx);
    });
    let tx = record(&ws, cx);
    tx.try_send(said("and said", true)).unwrap();
    cx.run_until_parked();
    assert!(!tick(cx), "nor over what you typed and said");
    assert_eq!(text(&ws, cx), "SYNC TEST typed and said");
}

/// Another microphone opens, here or in another window: the composer's is
/// off, its words kept.
#[gpui::test]
fn one_microphone_at_a_time(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-one");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    bcx.run_until_parked();
    let tx = record(&a, acx);
    tx.try_send(said("SYNC TEST first", false)).unwrap();
    acx.run_until_parked();
    b.update(bcx, |ws, cx| ws.start_dictation(cx));
    bcx.run_until_parked();
    assert!(a.read_with(acx, |ws, _| ws.dictation.is_none()), "the other window's is off");
    assert_eq!(text(&a, acx), "SYNC TEST first");
}

/// Live listens already: Record says so, and opens nothing.
#[gpui::test]
fn not_beside_live(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-live");
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, _| ws.live_on = true);
    crate::mic::LAST_ENGINE.with(|l| l.set(None));
    ws.update(cx, |ws, cx| ws.toggle_dictation(cx));
    assert!(crate::mic::LAST_ENGINE.with(|l| l.get()).is_none(), "no second microphone");
    assert!(told(super::LIVE_LISTENS, &ws, cx));
}

/// Live turned on while you record: what you said stays, and it says what
/// to do.
#[gpui::test]
fn live_doesnt_write_over_what_you_recorded(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-then-live");
    let (ws, cx) = open(cx);
    let tx = record(&ws, cx);
    tx.try_send(said("SYNC TEST kept", false)).unwrap();
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.toggle_live(window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.dictation.is_none() && !ws.live_on));
    assert_eq!(text(&ws, cx), "SYNC TEST kept");
    assert!(told(super::SEND_FIRST, &ws, cx));
    tx.try_send(said("SYNC TEST kept", true)).unwrap();
    cx.run_until_parked();

    // Recorded again, with nothing said: the first words are still there.
    let silent = record(&ws, cx);
    drop(silent);
    cx.run_until_parked();
    clear_log(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.toggle_live(window, cx));
    assert!(told(super::SEND_FIRST, &ws, cx), "after a silent one too");
    assert_eq!(text(&ws, cx), "SYNC TEST kept");

    // Before its first words are there: they come after, and stay.
    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    let tx = record(&ws, cx);
    ws.update(cx, |ws, cx| ws.stop_dictation(cx));
    clear_log(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.toggle_live(window, cx));
    assert!(told(super::SEND_FIRST, &ws, cx), "its last words are on their way");
    tx.try_send(said("SYNC TEST late", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST late");
}

/// A note open with the caret in its text, the AI on OpenRouter.
fn open_in_a_note(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    use learning_skills_core::editor::{Pos, Sel};
    let (ws, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.switch_provider_to(crate::app::Provider::OpenRouter, cx);
        let id = ws.lib(cx).roots()[0];
        ws.open(id, window, cx);
        ws.editor.update(cx, |ed, cx| {
            let mut blocks = learning_skills_core::format::markdown::from_markdown("SYNC TEST note");
            blocks[0].id = learning_skills_core::BlockId(7);
            ed.set_blocks(blocks, cx);
            ed.core.sel = Some(Sel::caret(Pos { block: learning_skills_core::BlockId(7), offset: 5 }));
        });
        let keys = gpui::Focusable::focus_handle(ws.editor.read(cx), cx);
        window.focus(&keys, cx);
    });
    cx.run_until_parked();
    (ws, cx)
}

fn placeholder(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| ws.agent_field.read(cx).placeholder_words().to_string())
}

const ASK: &str = "Ask the AI helper\u{2026}";

/// With the caret in the note just before: no sign over the note, the
/// field says it listens, the words come in the field, and the note stays
/// as it was.
#[gpui::test]
fn it_listens_in_the_ai_s_field_not_over_the_note(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-field");
    let (ws, cx) = open_in_a_note(cx);
    let note = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| {
        let ed = ws.editor.read(cx);
        (ed.core.doc.clone(), ed.core.sel)
    });
    let before = note(cx);
    assert!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).caret_bounds().is_some()), "the caret is drawn in the note");
    assert_eq!(placeholder(&ws, cx), ASK);

    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.dictate(None, rx, cx));
    assert_eq!(placeholder(&ws, cx), "Listening\u{2026}");
    assert!(cx.debug_bounds("mic-pill").is_none(), "nothing over the note");
    tx.try_send(said("SYNC TEST spoken", false)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST spoken");
    assert!(cx.debug_bounds("mic-pill").is_none());
    click("agent-mic", cx);
    tx.try_send(said("SYNC TEST spoken words", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST spoken words", "the last ones too");
    assert_eq!(placeholder(&ws, cx), ASK);
    assert_eq!(note(cx), before, "the note as it was, its caret too");
}

/// The microphone that can't start, fails or hears nothing leaves no
/// "Listening\u{2026}" behind; what went wrong is in the chat.
#[gpui::test]
fn listening_doesn_t_stay_behind(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-fails");
    let (ws, cx) = open_in_a_note(cx);
    let lines = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len());
    clear_log(&ws, cx);
    // (None starts in tests.)
    click("agent-mic", cx);
    assert!(!on(&ws, cx) && lines(cx) == 1, "it's said");
    assert_eq!(placeholder(&ws, cx), ASK);
    for (error, said_so) in [("(recognition error: the test's own)", true), ("(recognition error: No speech detected)", false)] {
        clear_log(&ws, cx);
        let tx = record(&ws, cx);
        assert_eq!(placeholder(&ws, cx), "Listening\u{2026}");
        tx.try_send(said(error, true)).unwrap();
        assert_eq!(placeholder(&ws, cx), ASK, "{error}");
        assert_eq!((on(&ws, cx), lines(cx) == 1, text(&ws, cx).as_str()), (false, said_so, ""), "{error}");
    }
    // Its recognizer gone without a word.
    let tx = record(&ws, cx);
    drop(tx);
    assert_eq!(placeholder(&ws, cx), ASK);
}

/// Whisper's last words come seconds later: the empty field says so, and
/// the microphone has the dots, also beside words.
#[gpui::test]
fn the_last_words_are_waited_for_in_the_panel(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-last");
    let (ws, cx) = open_in_a_note(cx);
    let dots = |cx: &mut VisualTestContext| cx.debug_bounds("live-is-Thinking").is_some();
    for (field, first) in [("", None), ("SYNC TEST half", Some("SYNC TEST half"))] {
        let tx = record(&ws, cx);
        ws.update(cx, |ws, _| ws.dictations.slow = true);
        if let Some(words) = first {
            tx.try_send(said(words, false)).unwrap();
            cx.run_until_parked();
        }
        assert!(!dots(cx), "not while it listens");
        click("agent-mic", cx);
        assert_eq!(text(&ws, cx), field);
        assert_eq!(placeholder(&ws, cx), "Writing the last words\u{2026}");
        assert!(dots(cx) && cx.debug_bounds("mic-pill").is_none());
        tx.try_send(said("SYNC TEST half and whole", true)).unwrap();
        cx.run_until_parked();
        assert_eq!(text(&ws, cx), "SYNC TEST half and whole");
        assert_eq!(placeholder(&ws, cx), ASK);
        assert!(!dots(cx));
        ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    }
}

/// Settings can cover the panel: the microphone goes off, its last words
/// still come.
#[gpui::test]
fn settings_over_it_stop_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-settings");
    let (ws, cx) = open_in_a_note(cx);
    let tx = record(&ws, cx);
    tx.try_send(said("SYNC TEST half", false)).unwrap();
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, None, window, cx));
    cx.run_until_parked();
    assert!(!on(&ws, cx));
    tx.try_send(said("SYNC TEST half and whole", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST half and whole");
}

/// Apple's older recognizer, as it behaves: let go of, it's cancelled, and
/// says so as an error.
struct Older {
    tx: async_channel::Sender<Transcript>,
    did: Did,
}

impl crate::dictation::Hears for Older {
    fn stop(&self) {
        self.did.borrow_mut().push("stopped");
    }
    fn last_words(&self) -> std::time::Duration {
        crate::dictation::LAST_WORDS_KEPT
    }
    fn is_whisper(&self) -> bool {
        false
    }
    fn ends_when_let_go(&self) -> bool {
        true
    }
}

impl Drop for Older {
    fn drop(&mut self) {
        self.did.borrow_mut().push("let go");
        let _ = self.tx.try_send(said("(recognition error: the test's was cancelled)", true));
    }
}

type Did = std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>;

/// Recording with `Older`: what it hears is sent on the channel, and what
/// was done to it.
fn record_older(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (async_channel::Sender<Transcript>, Did) {
    let (tx, rx) = async_channel::unbounded();
    let did = Did::default();
    let rec = Older { tx: tx.clone(), did: did.clone() };
    ws.update(cx, |ws, cx| ws.dictate(Some(Box::new(rec)), rx, cx));
    cx.run_until_parked();
    (tx, did)
}

const WRITING: &str = "Writing the last words\u{2026}";

fn waiting(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, _| ws.dictations.waiting() || !ws.dictations_ending.is_empty())
}

/// A short sentence and a quick click: the microphone closes at once, the
/// recognizer stays until its words are in.
#[gpui::test]
fn a_quick_click_loses_no_words(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-quick");
    let (ws, cx) = open_in_a_note(cx);
    clear_log(&ws, cx);
    for first in [None, Some("SYNC TEST short")] {
        ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
        let (tx, did) = record_older(&ws, cx);
        if let Some(words) = first {
            tx.try_send(said(words, false)).unwrap();
            cx.run_until_parked();
        }
        click("agent-mic", cx);
        assert!(!on(&ws, cx));
        assert_eq!(*did.borrow(), ["stopped"], "kept for its last words");
        if first.is_none() {
            assert_eq!(placeholder(&ws, cx), WRITING);
        }
        tx.try_send(said("SYNC TEST short sentence", true)).unwrap();
        cx.run_until_parked();
        assert_eq!(text(&ws, cx), "SYNC TEST short sentence", "all of it, once");
        assert_eq!(*did.borrow(), ["stopped", "let go"]);
        assert!(!waiting(&ws, cx));
    }
    // An empty last word takes nothing back.
    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    let (tx, _) = record_older(&ws, cx);
    tx.try_send(said("SYNC TEST heard", false)).unwrap();
    cx.run_until_parked();
    click("agent-mic", cx);
    tx.try_send(said("", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST heard");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len()), 0, "nothing went wrong");
}

/// One that never answers is let go of after the wait, and that's not said
/// as a failure; one that fails says so. Neither leaves anything behind.
#[gpui::test]
fn the_wait_for_last_words_ends(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-stuck");
    let (ws, cx) = open_in_a_note(cx);
    let lines = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len());
    clear_log(&ws, cx);
    let (tx, did) = record_older(&ws, cx);
    click("agent-mic", cx);
    assert!(waiting(&ws, cx));
    cx.executor().advance_clock(crate::dictation::LAST_WORDS_KEPT);
    cx.run_until_parked();
    assert_eq!(*did.borrow(), ["stopped", "let go"]);
    assert!(!waiting(&ws, cx) && lines(cx) == 0);
    assert_eq!(placeholder(&ws, cx), ASK);
    assert!(tx.try_send(said("SYNC TEST too late", true)).is_err(), "not heard any more");

    let (tx, _) = record_older(&ws, cx);
    tx.try_send(said("SYNC TEST kept", false)).unwrap();
    cx.run_until_parked();
    click("agent-mic", cx);
    tx.try_send(said("(recognition error: the test's own)", true)).unwrap();
    cx.run_until_parked();
    assert!(!waiting(&ws, cx) && lines(cx) == 1, "said once");
    assert_eq!(text(&ws, cx), "SYNC TEST kept");
}

/// Typed on after Return: neither the last words, silence nor the wait's
/// end sends it half written. A failure of one that went already doesn't hold back the next.
#[gpui::test]
fn what_s_typed_after_return_isn_t_sent(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-typed-on");
    let (ws, cx) = open_in_a_note(cx);
    let silence = "(recognition error: No speech detected)";
    for (last, then) in [(Some((silence, true)), ""), (None, ""), (Some(("and said", true)), " and said"), (Some(("and said", false)), " and said")] {
        clear_log(&ws, cx);
        ws.update(cx, |ws, cx| ws.set_agent_text("SYNC TEST typed", cx));
        let (tx, _) = record_older(&ws, cx);
        ws.update_in(cx, |ws, window, cx| {
            ws.send_agent_message(window, cx);
            assert!(ws.dictations.send);
            ws.set_agent_text("SYNC TEST typed and mo", cx);
        });
        if let Some((words, end)) = last {
            tx.try_send(said(words, end)).unwrap();
            cx.run_until_parked();
        }
        cx.executor().advance_clock(crate::dictation::LAST_WORDS_KEPT);
        cx.run_until_parked();
        assert!(!waiting(&ws, cx));
        assert_eq!(text(&ws, cx), format!("SYNC TEST typed{then} and mo"), "still there");
        assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len()), 0, "not sent");
    }

    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    let (one, _) = record_older(&ws, cx);
    click("agent-mic", cx);
    ws.update(cx, |ws, _| ws.dictations.sent());
    let (_two, _) = record_older(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    one.try_send(said("(recognition error: the test's own)", true)).unwrap();
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.dictations.send), "the second still goes");
}

/// The microphone on again before the first one's last words: each keeps
/// its place, and the first one's end doesn't stop the second.
#[gpui::test]
fn on_again_while_the_last_words_come(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-again");
    let (ws, cx) = open_in_a_note(cx);
    let (one, _) = record_older(&ws, cx);
    one.try_send(said("SYNC TEST one", false)).unwrap();
    cx.run_until_parked();
    click("agent-mic", cx);
    let (two, did) = record_older(&ws, cx);
    two.try_send(said("three", false)).unwrap();
    cx.run_until_parked();
    one.try_send(said("SYNC TEST one two", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST one two three");
    cx.executor().advance_clock(crate::dictation::LAST_WORDS_KEPT);
    cx.run_until_parked();
    assert!(on(&ws, cx) && did.borrow().is_empty(), "the second listens on");
    click("agent-mic", cx);
    two.try_send(said("three four", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST one two three four");
}

/// Return during the wait goes with the last words (`sent_once_tests`),
/// but not in a new chat or on another note: there they stay in the field.
/// Late words don't come into the question after one that went.
#[gpui::test]
fn late_words_don_t_go_elsewhere(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("dictation-elsewhere");
    let (ws, cx) = open_in_a_note(cx);
    for new_chat in [true, false] {
        clear_log(&ws, cx);
        ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
        let (tx, _) = record_older(&ws, cx);
        tx.try_send(said("SYNC TEST half", false)).unwrap();
        cx.run_until_parked();
        click("agent-mic", cx);
        ws.update_in(cx, |ws, window, cx| {
            ws.send_agent_message(window, cx);
            assert!(ws.dictations.send, "it waits for them");
            if new_chat {
                ws.new_chat(window, cx);
            } else {
                let other = ws.lib(cx).roots().iter().copied().find(|id| Some(*id) != ws.current).expect("another note");
                ws.open(other, window, cx);
            }
        });
        tx.try_send(said("SYNC TEST half and whole", true)).unwrap();
        cx.run_until_parked();
        assert_eq!(text(&ws, cx), "SYNC TEST half and whole");
        assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len()), 0, "not sent");
        assert!(!waiting(&ws, cx));
    }

    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    let (tx, _) = record_older(&ws, cx);
    tx.try_send(said("SYNC TEST first", false)).unwrap();
    cx.run_until_parked();
    click("agent-mic", cx);
    // (As sending it does.)
    ws.update(cx, |ws, cx| {
        ws.set_agent_text("SYNC TEST next", cx);
        ws.dictations.sent();
    });
    tx.try_send(said("SYNC TEST first and late", true)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), "SYNC TEST next");
}
