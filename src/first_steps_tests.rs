//! The first chat's three steps, from the first note to the quiz, and out
//! of each when something goes wrong. No AI is asked: the runs are fake,
//! and the notes "it" makes are made here.

use super::*;
use crate::agent_panel::ClaudeEvent;
use crate::chat::RunEvent;
use crate::new_chat::tests::{bounds, open_new};
use core::prelude::v1::test;

fn click(name: &'static str, cx: &mut VisualTestContext) {
    let at = bounds(cx, name).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn there(name: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(name).is_some()
}

fn queue(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> async_channel::Sender<RunEvent> {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    tx
}

fn end(tx: &async_channel::Sender<RunEvent>, words: &str, cx: &mut VisualTestContext) {
    if !words.is_empty() {
        tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta(words.into()))).unwrap();
    }
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
}

fn sent(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::User(t) = l { Some(t.clone()) } else { None }).collect())
}

fn step(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<usize> {
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let step = ws.read_with(cx, |ws, cx| says(ws, cx).map(|s| s.step));
    assert_eq!(there("first-strip", cx), step.is_some());
    if step.is_some() {
        assert!(there("first-skip", cx), "Skip is always there");
    }
    step
}

fn current(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> DocId {
    ws.read_with(cx, |ws, _| ws.current).expect("a note is open")
}

/// As the AI's `create_note` does: a note under `parent`.
fn piece(ws: &Entity<Workspace>, title: &str, parent: DocId, cx: &mut VisualTestContext) -> DocId {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note(title, Some(parent)).unwrap();
            sh.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("What it is.");
            id
        })
    })
}

fn write(ws: &Entity<Workspace>, id: DocId, words: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| sh.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(words));
    });
}

/// To step 2, with two notes made: the topic's note and the first of them.
fn at_two(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId, DocId) {
    let tx = queue(ws, cx);
    click("first-example", cx);
    let topic = current(ws, cx);
    let one = piece(ws, "SYNC TEST one", topic, cx);
    let two = piece(ws, "SYNC TEST two", topic, cx);
    end(&tx, "Two notes.", cx);
    assert_eq!(step(ws, cx), Some(2));
    (topic, one, two)
}

#[test]
fn what_s_kept_comes_back() {
    let (note, piece) = ("n".to_string(), "p".to_string());
    for at in [
        At::Asked { note: note.clone(), words: None },
        At::Asked { note: note.clone(), words: Some(String::new()) },
        At::Asked { note: note.clone(), words: Some("Break chess up".into()) },
        At::Write { note: note.clone(), piece: piece.clone(), was: "af3".into() },
        At::Written { note: note.clone(), piece: piece.clone() },
        At::Quiz { note, piece },
        At::Over,
    ] {
        assert_eq!(At::read(&at.kept()), at);
    }
    assert_eq!(At::read("something new\tx"), At::Over);
}

/// The whole way: a topic, the first note, his words, the check, the quiz;
/// then never again.
#[gpui::test]
fn from_a_topic_to_the_quiz(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-all");
    assert!(there("agent-first-chat", cx) && !there("agent-question", cx) && !there("first-strip", cx));
    let before = current(&ws, cx);
    let text = |id: DocId, ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| print(ws.lib(cx), id));
    let was = text(before, &ws, cx);

    let tx = queue(&ws, cx);
    click("first-example", cx);
    let topic = current(&ws, cx);
    assert_ne!(topic, before, "a new note");
    assert_eq!(sent(&ws, cx), [EXAMPLE]);
    assert_eq!(step(&ws, cx), None, "while it works");
    // He looks at another note meanwhile: the empty one stays.
    ws.update_in(cx, |ws, window, cx| ws.open(before, window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic)));
    let one = piece(&ws, "SYNC TEST one", topic, cx);
    piece(&ws, "SYNC TEST two", topic, cx);
    end(&tx, "Two notes.", cx);
    assert_eq!(step(&ws, cx), Some(2));

    click("first-open", cx);
    assert_eq!(current(&ws, cx), one);
    assert_eq!(step(&ws, cx), Some(2));
    assert!(!there("first-open", cx) && !there("first-check", cx), "it's open, and still the AI's words");
    write(&ws, one, "What it is.\n\nSYNC TEST my own words", cx);
    step(&ws, cx);
    assert!(there("first-check", cx));

    let tx = queue(&ws, cx);
    click("first-check", cx);
    assert_eq!(sent(&ws, cx).last().map(String::as_str), Some(CHECK));
    assert_eq!(step(&ws, cx), None);
    end(&tx, "Well said.", cx);
    assert_eq!(step(&ws, cx), Some(3));
    assert!(there("first-quiz-loud", cx));
    let tx = queue(&ws, cx);
    click("first-quiz", cx);
    end(&tx, "Question 1.", cx);
    assert_eq!(sent(&ws, cx).last().map(String::as_str), Some(QUIZ));
    assert_eq!(step(&ws, cx), None);
    assert_eq!(crate::persistence::read_meta(KEY).as_deref(), Some(OVER), "for good");
    assert_eq!(text(before, &ws, cx), was, "his note is as it was");
}

/// His own topic: the start is in the field, nothing is sent, and a second
/// press makes no second note.
#[gpui::test]
fn his_own_topic_starts_in_the_field(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-own");
    let count = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    let before = count(cx);
    click("first-own", cx);
    click("first-own", cx);
    assert_eq!(count(cx), before + 1);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), OWN);
    assert!(sent(&ws, cx).is_empty() && there("agent-first-chat", cx));
    assert!(ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window)));
    cx.simulate_input("chess");
    let tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    assert_eq!(sent(&ws, cx), [format!("{OWN}chess")]);
    let topic = current(&ws, cx);
    piece(&ws, "SYNC TEST one", topic, cx);
    end(&tx, "One note.", cx);
    assert_eq!(step(&ws, cx), Some(2));
}

/// Skip, at once: the usual empty chat, now and after a new start.
#[gpui::test]
fn skip_is_for_good(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-skip");
    click("first-skip", cx);
    assert!(there("agent-question", cx) && there("agent-use-voice", cx) && !there("agent-first-chat", cx));
    assert_eq!(FirstSteps::load().at, At::Over);
    // And from the strip.
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| set(c, At::New)));
    step(&ws, cx);
    at_two(&ws, cx);
    click("first-skip", cx);
    assert_eq!(step(&ws, cx), None);
    assert_eq!(FirstSteps::load().at, At::Over);
}

/// The AI fails, or makes no notes: it can be asked again, in the same chat.
#[gpui::test]
fn an_answer_that_fails_can_be_asked_again(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-fails");
    let tx = queue(&ws, cx);
    click("first-example", cx);
    let topic = current(&ws, cx);
    end(&tx, "", cx);
    assert_eq!(step(&ws, cx), Some(1));
    let tx = queue(&ws, cx);
    click("first-again", cx);
    assert_eq!((current(&ws, cx), sent(&ws, cx).len()), (topic, 2), "in the note it was for");
    let one = piece(&ws, "SYNC TEST one", topic, cx);
    end(&tx, "One note.", cx);
    assert_eq!(step(&ws, cx), Some(2));
    // The check fails as well.
    write(&ws, one, "SYNC TEST mine", cx);
    step(&ws, cx);
    let tx = queue(&ws, cx);
    click("first-check", cx);
    end(&tx, "", cx);
    assert_eq!(step(&ws, cx), Some(2));
    assert!(there("first-check", cx));
}

/// The first note is deleted, then all of them, then the topic's note.
#[gpui::test]
fn deleted_notes_dont_stop_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-deleted");
    let (topic, one, two) = at_two(&ws, cx);
    let delete = |id: DocId, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.remove(id)));
    };
    delete(one, cx);
    assert_eq!(step(&ws, cx), Some(2));
    click("first-open", cx);
    assert_eq!(current(&ws, cx), two, "the next one is the first");
    delete(two, cx);
    assert_eq!(step(&ws, cx), Some(1));
    assert!(there("first-own", cx), "an empty note without a name says no topic");
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.get_mut(topic).unwrap().title.text = "Chess".into()));
    assert_eq!(step(&ws, cx), Some(1));
    assert!(there("first-again", cx), "its name does");
    delete(topic, cx);
    assert_eq!(step(&ws, cx), Some(1));
    click("first-own", cx);
    assert!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)).starts_with(OWN));
}

/// A new chat, another AI, none at all, a new start: the step stays, and
/// what can't be asked isn't a button that does nothing.
#[gpui::test]
fn it_stays_across_chats_ais_and_starts(cx: &mut TestAppContext) {
    use crate::helper_check::Helper;
    let (ws, cx, _dir) = open_new(cx, "first-stays");
    let (_, one, _) = at_two(&ws, cx);
    write(&ws, one, "SYNC TEST mine", cx);
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    assert_eq!(step(&ws, cx), Some(2));
    assert!(there("agent-question", cx), "with the usual empty chat");
    let kept = ws.read_with(cx, |ws, cx| ws.chat.read(cx).first_steps.at.clone());
    assert_eq!(FirstSteps::load().at, kept);
    for (p, h) in [(Provider::Ollama, Helper::OllamaNotRunning), (Provider::Nobody, Helper::Ready)] {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.provider = p);
            ws.helper = (p, h);
        });
        assert_eq!(step(&ws, cx), Some(2), "{p:?}");
        let before = sent(&ws, cx).len();
        click("first-check", cx);
        assert_eq!(sent(&ws, cx).len(), before, "{p:?}: nothing sent");
    }
    click("first-skip", cx);
    assert_eq!(step(&ws, cx), None);
}

/// What the AI writes in the first note later isn't his; what he wrote
/// before he asked something else still is.
#[gpui::test]
fn only_his_own_words_count(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-whose");
    let (_, one, _) = at_two(&ws, cx);
    let ask = |words: &str, change: Option<&str>, cx: &mut VisualTestContext| {
        let tx = queue(&ws, cx);
        ws.update_in(cx, |ws, window, cx| {
            ws.set_agent_text(words, cx);
            ws.send_agent_message(window, cx);
        });
        cx.run_until_parked();
        if let Some(t) = change {
            // As its tools do: made, and in the journal.
            let before = ws.read_with(cx, |ws, cx| crate::ai_journal::Snapshot::take(ws.lib(cx), &[one]));
            write(&ws, one, t, cx);
            let entry = ws.read_with(cx, |ws, cx| before.entry(ws.lib(cx))).unwrap();
            crate::ai_journal::journal().push(entry);
        }
        end(&tx, "Done.", cx);
    };
    ask("SYNC TEST make it longer", Some("What it is, at length."), cx);
    assert_eq!(step(&ws, cx), Some(2));
    assert!(!there("first-check", cx), "the AI's words");
    write(&ws, one, "What it is, at length. SYNC TEST and mine", cx);
    ask("SYNC TEST something else", None, cx);
    assert_eq!(step(&ws, cx), Some(2));
    assert!(there("first-check", cx), "his, from before");
}

/// Someone with a saved chat never sees it.
#[gpui::test]
fn not_with_a_saved_chat(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-not");
    crate::persistence::save_chat(None, "SYNC TEST", &[Line::User("a".into()), Line::Assistant("b".into())]).unwrap();
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.chats = crate::persistence::list_chats()));
    assert_eq!(step(&ws, cx), None);
    assert!(there("agent-question", cx) && !there("agent-first-chat", cx));
}

/// In the narrowest panel nothing is cut off, and Tab reaches each button.
#[gpui::test]
fn it_fits_and_the_keys_reach_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-fits");
    ws.update(cx, |ws, cx| {
        ws.agent_width = crate::agent_panel::AGENT_MIN_W;
        crate::where_goes::sent_to(Provider::Claude);
        cx.notify();
    });
    cx.run_until_parked();
    let inside = |names: &[&'static str], cx: &mut VisualTestContext| {
        let panel = bounds(cx, "agent-panel");
        for n in names {
            let b = bounds(cx, n);
            assert!(b.left() > panel.left() && b.right() < panel.right(), "{n}: {b:?} in {panel:?}");
        }
    };
    inside(&["first-steps", "first-own", "first-example", "first-skip", "first-voice"], cx);
    let alike = |a: &'static str, b: &'static str, cx: &mut VisualTestContext| assert_eq!(bounds(cx, a).size.height, bounds(cx, b).size.height, "{a}, {b}");
    alike("first-own", "first-example", cx);
    ws.update_in(cx, |ws, window, cx| ws.focus_agent(window, cx));
    cx.run_until_parked();
    let on = |cx: &mut VisualTestContext| ws.update_in(cx, |ws, window, cx| FIRST.into_iter().find(|&d| ws.sent.chip_focus(AT + d as usize, cx).is_focused(window)));
    for want in FIRST.map(Some).into_iter().chain([None]) {
        cx.simulate_keystrokes("tab");
        assert_eq!(on(cx), want);
    }
    at_two(&ws, cx);
    inside(&["first-strip", "first-open", "first-skip"], cx);
    ws.update(cx, |ws, cx| {
        show(ws, Some(3), cx);
        cx.notify();
    });
    cx.run_until_parked();
    alike("first-quiz", "first-quiz-loud", cx);
}

/// For the pictures: at `step`, its notes made and the chat begun.
pub(crate) fn show(ws: &mut Workspace, step: Option<usize>, cx: &mut Context<Workspace>) {
    let Some(step) = step else { return };
    crate::where_goes::sent_to(Provider::Claude);
    let (note, piece, was) = ws.shared.update(cx, |sh, _| {
        let topic = sh.library.create_note("Machine learning", None).unwrap();
        let one = sh.library.create_note("What it is", Some(topic)).unwrap();
        let slug = |id| sh.library.slug(id).unwrap().to_string();
        (slug(topic), slug(one), print(&sh.library, one))
    });
    ws.chat.update(cx, |c, _| {
        c.show_chat(None, vec![Line::User(EXAMPLE.into()), Line::Assistant("I made six notes. Start with \u{201C}What it is\u{201D}.".into())], None);
        set(c, if step == 2 { At::Write { note, piece, was } } else { At::Quiz { note, piece } });
    });
}

/// What he writes while the AI answers something else is his.
#[gpui::test]
fn words_written_during_an_answer_count(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-during");
    let (_, one, _) = at_two(&ws, cx);
    let tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("SYNC TEST what is it?", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    write(&ws, one, "What it is. SYNC TEST mine", cx);
    end(&tx, "That.", cx);
    assert_eq!(step(&ws, cx), Some(2));
    assert!(there("first-check", cx));
}

/// The first note deleted, the next one opened from the sidebar: his words
/// there count.
#[gpui::test]
fn the_next_note_counts_when_opened_by_himself(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-next");
    let (_, one, two) = at_two(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, cx| {
            sh.library.remove(one);
            cx.notify();
        })
    });
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.open(two, window, cx));
    write(&ws, two, "SYNC TEST mine", cx);
    assert_eq!(step(&ws, cx), Some(2));
    assert!(there("first-check", cx));
}

/// He looks at a note of his own before he sends his topic: the topic still
/// goes to a new one.
#[gpui::test]
fn his_topic_never_goes_to_another_note(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-other");
    let mine = current(&ws, cx);
    click("first-own", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    cx.run_until_parked();
    let _tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text(&format!("{OWN}chess"), cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(sent(&ws, cx), [format!("{OWN}chess")]);
    assert!(!ws.read_with(cx, |ws, cx| ws.chat.read(cx).first_steps.own), "it went");
    let topic = current(&ws, cx);
    assert_ne!(topic, mine);
    let asked = ws.read_with(cx, |ws, cx| ws.chat.read(cx).first_steps.at == At::Asked { note: ws.lib(cx).slug(topic).unwrap().into(), words: Some(format!("{OWN}chess")) });
    assert!(asked);
}

/// It fails while he's in another note: the empty one doesn't stay.
#[gpui::test]
fn a_failed_turn_leaves_no_empty_note(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-empty");
    let mine = current(&ws, cx);
    let tx = queue(&ws, cx);
    click("first-example", cx);
    let topic = current(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic)));
    end(&tx, "", cx);
    assert!(!ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic)));
    assert_eq!(step(&ws, cx), Some(1));
    assert!(there("first-again", cx));
}

/// A line after the answer doesn't undo it; an error or a stop does.
#[test]
fn an_answer_with_a_line_after_it_is_one() {
    let (you, it) = (Line::User("q".into()), Line::Assistant("a".into()));
    assert!(answered(&[you.clone(), it.clone(), Line::System("This was too long.".into())]));
    assert!(!answered(&[it.clone(), you.clone()]));
    assert!(!answered(&[you.clone(), it.clone(), Line::Error("no".into())]));
    assert!(!answered(&[you, it, Line::System(crate::chat::STOPPED.into())]));
}

/// The first note locked from the AI: nothing is sent, and it isn't over.
#[gpui::test]
fn a_locked_note_isnt_asked_about(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-locked");
    let (_, one, _) = at_two(&ws, cx);
    write(&ws, one, "SYNC TEST mine", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| crate::persistence::save_changes(&mut sh.library)));
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[one], true).unwrap());
    step(&ws, cx);
    let before = sent(&ws, cx).len();
    click("first-check", cx);
    assert_eq!(sent(&ws, cx).len(), before);
    assert_eq!(step(&ws, cx), Some(2));
}

/// A window with room for one panel: his topic's field is in front, not the
/// new note.
#[gpui::test]
fn in_a_narrow_window_the_ai_stays_in_front(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-narrow");
    cx.simulate_resize(size(px(520.), px(800.)));
    ws.update(cx, |ws, cx| {
        ws.panel_to_front(crate::narrow::Front::Ai, cx);
        cx.notify();
    });
    cx.run_until_parked();
    click("first-own", cx);
    assert!(there("agent-first-chat", cx), "still there");
    assert!(ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window)));
}

/// The AI changes the first note, and he undoes that: neither is his.
#[gpui::test]
fn an_undone_change_of_the_ai_isnt_his(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-undone");
    let (_, one, _) = at_two(&ws, cx);
    let was = ws.read_with(cx, |ws, cx| ws.lib(cx).get(one).unwrap().blocks[0].text.text.clone());
    let before = ws.read_with(cx, |ws, cx| crate::ai_journal::Snapshot::take(ws.lib(cx), &[one]));
    write(&ws, one, "SYNC TEST longer, by the AI", cx);
    let entry = ws.read_with(cx, |ws, cx| before.entry(ws.lib(cx))).unwrap();
    crate::ai_journal::journal().push(entry);
    // The step as it was before that change.
    ws.update(cx, |ws, cx| {
        let slug = |id| ws.lib(cx).slug(id).unwrap().to_string();
        let at = At::Write { note: slug(ws.lib(cx).parent(one).unwrap()), piece: slug(one), was: print_of(&[]) };
        ws.chat.update(cx, |c, _| set(c, at));
    });
    assert_eq!(step(&ws, cx), Some(2));
    assert!(!there("first-check", cx), "the AI's");
    write(&ws, one, &was, cx);
    step(&ws, cx);
    assert!(!there("first-check", cx), "undone");
    let kept = ws.read_with(cx, |ws, cx| next(ws.chat.read(cx), ws.lib(cx), true).at);
    assert!(matches!(kept, At::Write { was: w, .. } if w == ws.read_with(cx, |ws, cx| print(ws.lib(cx), one))), "kept as the AI's");
    write(&ws, one, "SYNC TEST mine", cx);
    step(&ws, cx);
    assert!(there("first-check", cx));
}

/// The AI only asks something back while he's in another note: the empty
/// note goes, and "Ask again" makes another and names the topic.
#[gpui::test]
fn asked_again_the_topic_is_named(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-back");
    let mine = current(&ws, cx);
    click("first-own", cx);
    let topic = current(&ws, cx);
    cx.simulate_input("chess");
    let tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    cx.run_until_parked();
    end(&tx, "How deep shall I go?", cx);
    assert!(!ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic)), "nothing in it");
    assert_eq!(step(&ws, cx), Some(1));
    let tx = queue(&ws, cx);
    click("first-again", cx);
    assert_eq!(sent(&ws, cx).last(), Some(&format!("{OWN}chess")));
    let topic = current(&ws, cx);
    assert_ne!(topic, mine);
    // It's kept while it has a title.
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.get_mut(topic).unwrap().title.text = "Chess".into()));
    end(&tx, "", cx);
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic)));
}

/// Closed in the middle of an answer: the empty note goes at the next
/// start, unless it's open or has something in it.
#[gpui::test]
fn a_note_left_empty_goes_at_the_next_start(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-start");
    let mine = current(&ws, cx);
    click("first-own", cx);
    let topic = current(&ws, cx);
    // As after a start: nothing was made in this run.
    let restart = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, _| sh.made_here.clear());
            at_start(ws, cx);
        });
        cx.run_until_parked();
        ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic))
    };
    assert!(restart(&ws, cx), "it's open");
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.made_here.clear()));
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    write(&ws, topic, "SYNC TEST mine", cx);
    assert!(restart(&ws, cx), "it has words");
    write(&ws, topic, "", cx);
    assert!(!restart(&ws, cx));
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(mine)));
}

/// He had chats and deleted them all: the steps don't come back.
#[gpui::test]
fn after_a_chat_they_never_come_back(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-had");
    assert!(there("agent-first-chat", cx));
    let chats = |ws: &Entity<Workspace>, all: Vec<crate::persistence::ChatSummary>, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, cx| {
                sh.chats = all;
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    let tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("SYNC TEST hello", cx);
        ws.send_agent_message(window, cx);
    });
    end(&tx, "Hello.", cx);
    assert!(!ws.read_with(cx, |ws, cx| ws.sh(cx).chats.is_empty()));
    chats(&ws, Vec::new(), cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.show_chat(None, Vec::new(), None)));
    assert_eq!(step(&ws, cx), None);
    assert!(there("agent-question", cx) && !there("agent-first-chat", cx));
    assert_eq!(FirstSteps::load().at, At::Over);
}

/// The quiz fails, or is stopped: it's offered again.
#[gpui::test]
fn a_quiz_that_fails_isnt_the_end(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-quizfail");
    ws.update(cx, |ws, cx| {
        show(ws, Some(3), cx);
        cx.notify();
    });
    assert_eq!(step(&ws, cx), Some(3));
    let tx = queue(&ws, cx);
    click("first-quiz", cx);
    end(&tx, "", cx);
    assert_eq!(step(&ws, cx), Some(3));
    let tx = queue(&ws, cx);
    click("first-quiz", cx);
    end(&tx, "Question 1.", cx);
    assert_eq!(step(&ws, cx), None);
    assert_eq!(FirstSteps::load().at, At::Over);
}

/// "Ask again" on a locked note says so, and sends nothing.
#[gpui::test]
fn asked_again_a_locked_note_says_so(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-againlock");
    let tx = queue(&ws, cx);
    click("first-example", cx);
    let topic = current(&ws, cx);
    end(&tx, "", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| crate::persistence::save_changes(&mut sh.library)));
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[topic], true).unwrap());
    step(&ws, cx);
    let before = sent(&ws, cx).len();
    click("first-again", cx);
    assert_eq!(sent(&ws, cx).len(), before);
    assert!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text().is_some()));
}

/// The same words typed on a note of his own, without "My own topic…":
/// they're about that note.
#[gpui::test]
fn the_same_words_by_himself_stay_with_his_note(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-typed");
    let mine = current(&ws, cx);
    let tx = queue(&ws, cx);
    click("first-example", cx);
    end(&tx, "", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    cx.run_until_parked();
    let _tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text(&format!("{OWN}openings"), cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), mine);
}

/// A question about the topic's note still waits when the first answer made
/// nothing: the note stays for it.
#[gpui::test]
fn a_note_a_question_waits_for_stays(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-waits");
    let mine = current(&ws, cx);
    let tx = queue(&ws, cx);
    let _tx = queue(&ws, cx);
    click("first-example", cx);
    let topic = current(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("SYNC TEST only the start", cx);
        ws.send_agent_message(window, cx);
    });
    ws.update_in(cx, |ws, window, cx| ws.open(mine, window, cx));
    cx.run_until_parked();
    end(&tx, "How deep?", cx);
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(topic)));
    assert_eq!(sent(&ws, cx).last().map(String::as_str), Some("SYNC TEST only the start"));
}

/// Something else was asked from the empty topic's note: there's nothing to
/// ask again, so his topic is asked for.
#[gpui::test]
fn without_a_topic_it_asks_for_one(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open_new(cx, "first-notopic");
    click("first-own", cx);
    let tx = queue(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("SYNC TEST how do I make a table?", cx);
        ws.send_agent_message(window, cx);
    });
    end(&tx, "Like this.", cx);
    assert_eq!(step(&ws, cx), Some(1));
    assert!(there("first-own", cx) && !there("first-again", cx));
}
