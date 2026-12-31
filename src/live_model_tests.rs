//! Live's Claude keeps up (`LiveSession::is_old`, `Told`): the model, the
//! effort, the tools, the chat and the open note, each from the next
//! question on and never in the middle of an answer. With a made-up
//! `claude`, never the real one.

use crate::agent_panel::Line;
use crate::app::{LIVE_DUE_AFTER, LIVE_FAILED, Provider, Workspace};
use crate::persistence::write_meta;
use crate::settings::{AI_CLAUDE_EFFORT_KEY, AI_CLAUDE_MODEL_KEY};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A `claude` that stays, and answers each turn as `claude-haiku-5-5`
/// once `hold` is gone. Each run writes its arguments to `args.N` and what
/// it's sent to `said.N`.
struct Fake(PathBuf);

impl Fake {
    fn new() -> Fake {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::persistence::app_dir().join("fake-claude");
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"#!/bin/sh
D="$(dirname "$0")"
N=1
while [ -e "$D/args.$N" ]; do N=$((N+1)); done
printf '%s\n' "$@" > "$D/args.$N"
while IFS= read -r line; do
  echo '{"type":"system","subtype":"init","mcp_servers":[{"name":"learning-skills-app","status":"connected"}]}'
  printf '%s\n' "$line" >> "$D/said.$N"
  while [ -e "$D/hold" ]; do sleep 0.02; done
  echo '{"type":"assistant","message":{"model":"claude-haiku-5-5","content":[{"type":"text","text":"Fine."}]},"parent_tool_use_id":null}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"Fine."}'
done
"#;
        std::fs::write(dir.join("claude"), script).unwrap();
        std::fs::set_permissions(dir.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        Fake(dir)
    }

    fn hold(&self, on: bool) {
        let f = self.0.join("hold");
        if on { std::fs::write(f, "").unwrap() } else { std::fs::remove_file(f).unwrap() }
    }

    /// The runs so far.
    fn runs(&self) -> usize {
        (1..).take_while(|n| self.0.join(format!("args.{n}")).exists()).count()
    }

    /// What follows `flag` in run `n`'s arguments.
    fn arg(&self, n: usize, flag: &str) -> Option<String> {
        let args = std::fs::read_to_string(self.0.join(format!("args.{n}"))).unwrap();
        let args: Vec<&str> = args.lines().collect();
        args.iter().position(|a| *a == flag).map(|i| args[i + 1].to_string())
    }

    /// The turns run `n` got, once there are `many`.
    fn said(&self, n: usize, many: usize) -> Vec<String> {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let got: Vec<String> = std::fs::read_to_string(self.0.join(format!("said.{n}")))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .map(|v| v["message"]["content"].as_str().unwrap_or_default().to_string())
                .collect();
            if got.len() >= many || Instant::now() > until {
                assert_eq!(got.len(), many, "run {n}: {got:?}");
                return got;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A window with Live on, its `claude` told of the chat and the open note.
fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (Entity<Workspace>, &'a mut VisualTestContext, Fake, impl Sized + use<>) {
    let dir = crate::persistence::held_test_dir(name);
    write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Claude));
    cx.run_until_parked();
    let fake = Fake::new();
    (ws, cx, fake, dir)
}

fn live(ws: &Entity<Workspace>, fake: &Fake, cx: &mut VisualTestContext) {
    let (tx, rx) = async_channel::unbounded();
    let web = crate::web_pages::Web::now();
    let session = crate::live::LiveSession::spawn(&fake.0.join("claude"), &fake.0.join("none.json"), web, tx).unwrap();
    ws.update(cx, |ws, cx| {
        ws.live_begins(&session, cx);
        ws.live_on = true;
        ws.live_session = Some(session.into());
        ws.spawn_live_claude_pump(rx, cx);
    });
}

fn note(ws: &Entity<Workspace>, title: &str, body: &str, cx: &mut VisualTestContext) -> DocId {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let id = s.library.create_note(title, None).unwrap();
            s.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(body);
            crate::persistence::save_changes(&mut s.library);
            id
        })
    })
}

fn show(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
}

fn say(ws: &Entity<Workspace>, words: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.dispatch_live_utterance(words.into(), cx));
    cx.run_until_parked();
}

/// Until the answer under way has come (its events are looked for on a
/// timer the test moves).
fn answered(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let until = Instant::now() + Duration::from_secs(20);
    while ws.read_with(cx, |ws, cx| ws.chat.read(cx).busy()) {
        assert!(Instant::now() < until, "no answer came");
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Workspace::LIVE_POLL);
        cx.run_until_parked();
    }
}

/// The moment after an answer, when what waited goes. Whoever is speaking
/// goes on being heard: the recogniser isn't started again.
fn what_waited_goes(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let listening = ws.read_with(cx, |ws, _| ws.live_gen);
    cx.executor().advance_clock(LIVE_DUE_AFTER);
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.live_gen), listening);
}

fn field(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_text(cx))
}

fn asked(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::User(t) = l { Some(t.clone()) } else { None }).collect())
}

/// Another model, then another effort: each counts from the next question,
/// with the chat's earlier turns told. Nothing changed: the same run.
#[gpui::test]
fn a_changed_model_counts_from_the_next_question(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model");
    live(&ws, &fake, cx);
    say(&ws, "What is a zebrafish?", cx);
    answered(&ws, cx);
    say(&ws, "Where does it live?", cx);
    answered(&ws, cx);
    assert_eq!(fake.said(1, 2), ["What is a zebrafish?", "Where does it live?"]);
    assert_eq!((fake.runs(), fake.arg(1, "--model")), (1, None));

    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "And its colours?", cx);
    let got = fake.said(2, 1).remove(0);
    assert_eq!((fake.runs(), fake.arg(2, "--model").as_deref()), (2, Some("opus")));
    assert!(got.contains("User: What is a zebrafish?") && got.contains("Assistant: Fine.") && got.ends_with("And its colours?"), "{got}");
    assert_eq!(got.matches("And its colours?").count(), 1, "the question itself is no earlier turn");
    answered(&ws, cx);

    write_meta(AI_CLAUDE_EFFORT_KEY, "low");
    say(&ws, "And its size?", cx);
    fake.said(3, 1);
    assert_eq!((fake.arg(3, "--model").as_deref(), fake.arg(3, "--effort").as_deref()), (Some("opus"), Some("low")));
    answered(&ws, cx);
    assert_eq!(asked(&ws, cx).len(), 4, "one chat");
    assert!(ws.read_with(cx, |ws, _| ws.live_on));
}

/// Under Live's answers too: only that another model wrote it than the one
/// chosen, never the name alone (the made-up `claude` is always Haiku).
#[gpui::test]
fn live_s_answers_say_only_when_another_model_wrote_them(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-under");
    live(&ws, &fake, cx);
    for (model, words) in [("", "one"), ("haiku", "two"), ("opus", "three")] {
        write_meta(AI_CLAUDE_MODEL_KEY, model);
        say(&ws, words, cx);
        answered(&ws, cx);
    }
    let under: Vec<Option<String>> = ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        c.agent_log.iter().enumerate().filter(|(_, l)| matches!(l, Line::Assistant(_))).map(|(i, _)| c.line_notes.get(&i).cloned()).collect()
    });
    assert_eq!(under, [None, None, Some("You chose Opus, but Haiku 5.5 answered".into())]);
}

/// Changed while an answer comes: that answer ends with the model it began
/// with. What's said meanwhile waits in the field, and goes to the new one
/// by itself.
#[gpui::test]
fn never_in_the_middle_of_an_answer(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-answering");
    live(&ws, &fake, cx);
    fake.hold(true);
    say(&ws, "one", cx);
    fake.said(1, 1);
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "two", cx);
    assert_eq!((field(&ws, cx).as_str(), asked(&ws, cx), fake.runs()), ("two", vec!["one".to_string()], 1));
    assert!(ws.read_with(cx, |ws, _| ws.live_session.as_ref().unwrap().running()), "it goes on answering");
    fake.hold(false);
    answered(&ws, cx);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().any(|l| matches!(l, Line::Assistant(t) if t == "Fine."))), "in full");
    what_waited_goes(&ws, cx);
    // What's being said as it goes is heard on, and goes after it.
    ws.update(cx, |ws, cx| assert!(ws.live_heard(ws.live_gen, learning_skills_speech::Transcript { text: "three".into(), is_final: false }, cx)));
    assert_eq!(field(&ws, cx), "three");
    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    assert!(fake.said(2, 1)[0].ends_with("two"));
    assert_eq!(fake.arg(2, "--model").as_deref(), Some("opus"));
    assert_eq!((field(&ws, cx).as_str(), asked(&ws, cx)), ("", vec!["one".to_string(), "two".into()]), "once");
}

/// Live ended with words waiting: they stay in the field, unsent.
#[gpui::test]
fn words_that_wait_outlive_live(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-stopped");
    live(&ws, &fake, cx);
    fake.hold(true);
    say(&ws, "one", cx);
    fake.said(1, 1);
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "two", cx);
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    cx.executor().advance_clock(LIVE_DUE_AFTER * 2);
    cx.run_until_parked();
    assert_eq!((field(&ws, cx).as_str(), asked(&ws, cx).len(), fake.runs()), ("two", 1, 1));
    fake.hold(false);
}

/// Live's Claude begins without the chat so far. One that Ollama had still
/// goes to it with a typed message, so the notice stays; and what Claude
/// says is new to Ollama. A new session is told all of it.
#[gpui::test]
fn a_live_claude_that_wasnt_told_the_chat_hasnt_got_it(cx: &mut TestAppContext) {
    use crate::app::Provider::{Claude, Ollama};
    let (ws, cx, fake, _dir) = open(cx, "live-model-notice");
    let also = |p, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| {
                c.provider = p;
                let also = c.also_gets();
                c.provider = Claude;
                also
            })
        })
    };
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.agent_log.extend([Line::User("for Ollama".into()), Line::Assistant("yes".into())]);
            c.asks(Ollama);
            c.it_got_there();
        });
    });
    assert_eq!((also(Claude, cx), also(Ollama, cx)), (Some(Claude), None));
    live(&ws, &fake, cx);
    say(&ws, "one", cx);
    answered(&ws, cx);
    assert!(!fake.said(1, 1)[0].contains("for Ollama"));
    assert_eq!((also(Claude, cx), also(Ollama, cx)), (Some(Claude), Some(Ollama)));
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "two", cx);
    answered(&ws, cx);
    assert!(fake.said(2, 1)[0].contains("for Ollama"));
    assert_eq!((also(Claude, cx), also(Ollama, cx)), (None, Some(Ollama)));
}

/// The microphone can't start again while Claude still answers: Live ends,
/// and the chat isn't left busy.
#[gpui::test]
fn an_answer_under_way_ends_when_live_cant_listen(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-deaf");
    fake.hold(true);
    live(&ws, &fake, cx);
    say(&ws, "one", cx);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).busy()));
    // (No recognizer starts in tests.)
    let silence = learning_skills_speech::Transcript { text: "(recognition error: No speech detected)".into(), is_final: true };
    ws.update(cx, |ws, cx| ws.live_heard(ws.live_gen, silence, cx));
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert!(!ws.live_on && !c.busy(), "{:?}", c.agent_log);
        assert!(matches!(&c.agent_log[..], [Line::User(q), Line::System(_)] if q == "one"), "{:?}", c.agent_log);
    });
    fake.hold(false);
}

/// The new one doesn't start: nothing is lost, and Live says so.
#[gpui::test]
fn a_new_one_that_cant_start_loses_nothing(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-gone");
    live(&ws, &fake, cx);
    say(&ws, "one", cx);
    answered(&ws, cx);
    std::fs::remove_file(fake.0.join("claude")).unwrap();
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "two", cx);
    assert_eq!((field(&ws, cx).as_str(), asked(&ws, cx).len()), ("two", 1));
    assert!(ws.read_with(cx, |ws, cx| !ws.live_on && ws.chat.read(cx).agent_log.iter().any(|l| matches!(l, Line::Error(t) if t == LIVE_FAILED))));
}

/// A tool switched on reaches a Live that runs.
#[gpui::test]
fn a_tool_switched_on_counts_too(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-tools");
    let switch = |on: bool| {
        let off = crate::persistence::open().map(|c| crate::ai_tools::changed_in(&c, "add_page", on).unwrap()).unwrap();
        write_meta(crate::ai_tools::OFF_KEY, &off);
    };
    switch(false);
    live(&ws, &fake, cx);
    say(&ws, "one", cx);
    answered(&ws, cx);
    switch(true);
    say(&ws, "two", cx);
    fake.said(2, 1);
}

/// A new chat starts empty: nothing of the one before it is known.
#[gpui::test]
fn another_chat_is_another_memory(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-model-chat");
    live(&ws, &fake, cx);
    say(&ws, "My cat is called Miso.", cx);
    answered(&ws, cx);
    let first = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    say(&ws, "What's my cat called?", cx);
    let got = fake.said(2, 1).remove(0);
    assert!(!got.contains("Miso") && !got.contains("# Conversation so far"), "{got}");
    answered(&ws, cx);
    // Back in the first one, what was said there is known again.
    ws.update_in(cx, |ws, window, cx| ws.open_chat(first, window, cx));
    say(&ws, "And now?", cx);
    let got = fake.said(3, 1).remove(0);
    assert!(got.contains("Miso") && !got.contains("What's my cat called?"), "{got}");
    answered(&ws, cx);
}

/// "This note" is the one open when it's said, not the one Live started
/// with; the run and its memory go on.
#[gpui::test]
fn this_note_is_the_one_open_now(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-note");
    let rivers = note(&ws, "SYNC TEST rivers", "The Nile floods.", cx);
    let stars = note(&ws, "SYNC TEST stars", "Vega is bright.", cx);
    show(&ws, rivers, cx);
    live(&ws, &fake, cx);
    say(&ws, "Add this to this note.", cx);
    answered(&ws, cx);
    show(&ws, stars, cx);
    say(&ws, "Add this to this note.", cx);
    answered(&ws, cx);
    say(&ws, "And this.", cx);
    answered(&ws, cx);
    let got = fake.said(1, 3);
    assert_eq!((got[0].as_str(), got[2].as_str()), ("Add this to this note.", "And this."), "told once");
    assert!(got[1].contains(&format!("target `id:{}`", stars.0)) && got[1].contains("Vega is bright."), "{}", got[1]);
    assert!(!got[1].contains(&format!("`id:{}`", rivers.0)) && got[1].ends_with("Add this to this note."), "{}", got[1]);
    assert_eq!(fake.runs(), 1);
}

/// Said while an answer comes, with another note open each time: each
/// goes after the answer before it, about the note that was open when it
/// was said, and the running answer isn't told of any.
#[gpui::test]
fn what_waits_keeps_its_note(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-note-waits");
    let [one, two, three] = ["one", "two", "three"].map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("Body {t}."), cx));
    show(&ws, one, cx);
    live(&ws, &fake, cx);
    fake.hold(true);
    say(&ws, "first to this note", cx);
    fake.said(1, 1);
    show(&ws, two, cx);
    say(&ws, "second to this note", cx);
    show(&ws, three, cx);
    // As a recogniser brings it: after what's in the field.
    let all = format!("{} third to this note", field(&ws, cx));
    say(&ws, &all, cx);
    assert_eq!(field(&ws, cx), "second to this note third to this note");
    assert_eq!((fake.said(1, 1).len(), asked(&ws, cx).len()), (1, 1), "nothing goes in the middle");
    show(&ws, one, cx);
    fake.hold(false);
    answered(&ws, cx);
    what_waited_goes(&ws, cx);
    let got = fake.said(1, 2).remove(1);
    assert!(got.contains(&format!("target `id:{}`", two.0)) && got.ends_with("second to this note"), "{got}");
    assert!(!got.contains("On screen now") && got.contains("looking at another note"), "that's another note's: {got}");
    assert_eq!(field(&ws, cx), "third to this note");
    answered(&ws, cx);
    what_waited_goes(&ws, cx);
    let got = fake.said(1, 3).remove(2);
    assert!(got.contains(&format!("target `id:{}`", three.0)) && got.ends_with("third to this note"), "{got}");
    assert_eq!((field(&ws, cx).as_str(), asked(&ws, cx).len(), fake.runs()), ("", 3, 1));
}

/// Another note opened between the words and their sending: they're about
/// the one that was open as they were heard.
#[gpui::test]
fn another_note_before_the_words_go(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-note-heard");
    let [one, two, three] = ["one", "two", "three"].map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("Body {t}."), cx));
    show(&ws, one, cx);
    live(&ws, &fake, cx);
    show(&ws, two, cx);
    let heard = |text: &str| learning_skills_speech::Transcript { text: text.into(), is_final: false };
    ws.update(cx, |ws, cx| ws.live_heard(ws.live_gen, heard("Add this to this note"), cx));
    show(&ws, three, cx);
    ws.update(cx, |ws, cx| ws.commit_live_pending(cx));
    let got = fake.said(1, 1).remove(0);
    assert!(got.contains(&format!("target `id:{}`", two.0)) && got.ends_with("Add this to this note"), "{got}");
    // Typed: the one open as it's sent.
    answered(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.set_agent_text("And this", cx);
        ws.commit_live_pending(cx);
    });
    let got = fake.said(1, 2).remove(1);
    assert!(got.contains(&format!("target `id:{}`", three.0)), "{got}");
}

/// Waiting words changed by hand are new words: the same ones, said later
/// about another note, are about that one.
#[gpui::test]
fn changed_words_dont_keep_the_old_note(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-due-changed");
    let [one, two] = ["one", "two"].map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("Body {t}."), cx));
    show(&ws, one, cx);
    live(&ws, &fake, cx);
    fake.hold(true);
    say(&ws, "first", cx);
    fake.said(1, 1);
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "a", cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.live_due.len()), 1);
    let clear = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.agent_open = true;
            cx.notify();
        });
        cx.run_until_parked();
        ws.update_in(cx, |ws, window, cx| window.focus(&ws.agent_field.focus_handle(cx), cx));
        cx.simulate_keystrokes("cmd-a backspace");
    };
    clear(cx);
    assert_eq!((field(&ws, cx).as_str(), ws.read_with(cx, |ws, _| ws.live_due.len())), ("", 0));
    show(&ws, two, cx);
    say(&ws, "a", cx);
    assert_eq!(ws.read_with(cx, |ws, cx| (ws.live_due.len(), ws.live_due[0].note == ws.current_uid(cx))), (1, true));
    // Heard and not gone yet, and changed by hand: the same.
    clear(cx);
    let hear = |t: &str, cx: &mut VisualTestContext| {
        let heard = learning_skills_speech::Transcript { text: t.into(), is_final: false };
        ws.update(cx, |ws, cx| assert!(ws.live_heard(ws.live_gen, heard, cx)));
    };
    hear("this one", cx);
    show(&ws, one, cx);
    assert!(ws.read_with(cx, |ws, cx| ws.live_note.as_ref().is_some_and(|n| n.note != ws.current_uid(cx))), "heard on the other");
    clear(cx);
    assert!(ws.read_with(cx, |ws, _| ws.live_note.is_none()));
    // The same words heard again don't bring it back; new ones do count.
    hear("this one", cx);
    assert_eq!((field(&ws, cx).as_str(), ws.read_with(cx, |ws, _| ws.live_note.is_none())), ("", true));
    hear("this one now", cx);
    assert!(ws.read_with(cx, |ws, _| ws.live_note.is_some()));
    fake.hold(false);
}

/// A turn sent during another may be answered with it, or right after it:
/// a moment is left for it to begin, and no longer.
#[test]
fn a_turn_sent_during_another_is_waited_for() {
    let line = |t: &str| serde_json::json!({ "type": t, "subtype": if t == "system" { "init" } else { "" } });
    let (now, mut a) = (Instant::now(), crate::live::Answers::default());
    assert!(!a.coming(now));
    a.sent();
    a.line(&line("system"), now);
    assert!(a.coming(now));
    a.line(&line("result"), now);
    assert!(!a.coming(now), "the only one: at once");
    a.sent();
    a.sent();
    a.line(&line("result"), now);
    assert!(a.coming(now) && !a.coming(now + crate::live::MORE_WITHIN), "taken into the first");
    a.line(&line("system"), now);
    assert!(a.coming(now + crate::live::MORE_WITHIN), "one of its own");
    a.line(&line("result"), now);
    assert!(!a.coming(now));
    // A third, sent as the second hasn't begun: both are still to come.
    a.sent();
    a.sent();
    a.line(&line("result"), now);
    a.sent();
    a.line(&line("system"), now);
    a.line(&line("result"), now);
    assert!(a.coming(now));
}

/// An edit where the cursor is, for a question about a note he has left:
/// refused, and the note he's in stays as it is. One the AI opened itself
/// is its own to edit.
#[gpui::test]
fn an_edit_at_the_cursor_stays_in_its_note(cx: &mut TestAppContext) {
    let (ws, cx, _fake, _dir) = open(cx, "live-note-cursor");
    write_meta(crate::ai_lock::TRUST_KEY, "edits");
    let [one, two] = ["one", "two"].map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("Body {t}."), cx));
    show(&ws, one, cx);
    let turn = crate::ai_journal::new_turn();
    crate::mcp_bridge::question_about(turn, Some(one));
    show(&ws, two, cx);
    let insert = serde_json::json!({ "id": "edit.insert_at_cursor", "args": { "markdown": "Added." } });
    let call = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |ws, window, cx| {
            let _t = crate::ai_journal::Applying::new(Some(turn));
            ws.apply_call("run_command", &insert, crate::mcp::Asked::No, window, cx).map(|_| ())
        })
    };
    assert_eq!(call(cx), Err(crate::mcp_bridge::ELSEWHERE.to_string()));
    let text = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| format!("{:?}", ws.lib(cx).get(two).unwrap().blocks));
    assert!(!text(cx).contains("Added."));
    show(&ws, one, cx);
    assert_ne!(call(cx), Err(crate::mcp_bridge::ELSEWHERE.to_string()), "back in it");
    assert!(!text(cx).contains("Added."));
    // One the AI opens itself is its own to edit.
    ws.update_in(cx, |ws, window, cx| {
        let _t = crate::ai_journal::Applying::new(Some(turn));
        let open = serde_json::json!({ "id": "note.open", "args": { "note": two.0.to_string() } });
        assert!(ws.apply_call("run_command", &open, crate::mcp::Asked::No, window, cx).is_ok());
        assert_eq!(ws.current, Some(two));
    });
    assert_ne!(call(cx), Err(crate::mcp_bridge::ELSEWHERE.to_string()), "opened by the AI");
    // Another question doesn't lift it, and one asked with no note open
    // edits none.
    show(&ws, one, cx);
    crate::mcp_bridge::question_about(crate::ai_journal::new_turn(), Some(one));
    assert_eq!(call(cx), Err(crate::mcp_bridge::ELSEWHERE.to_string()));
    crate::mcp_bridge::question_about(turn, None);
    assert_eq!(call(cx), Err(crate::mcp_bridge::ELSEWHERE.to_string()));
}

/// Said while the greeting is still being answered: kept to its note too.
#[gpui::test]
fn words_during_the_greeting_keep_to_their_note(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-greeting-cursor");
    write_meta(crate::ai_lock::TRUST_KEY, "edits");
    let [one, two] = ["one", "two"].map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("Body {t}."), cx));
    show(&ws, one, cx);
    fake.hold(true);
    live(&ws, &fake, cx);
    let session = ws.read_with(cx, |ws, _| ws.live_session.clone().unwrap());
    session.send_user("(starting a voice session)");
    say(&ws, "add a line here", cx);
    show(&ws, two, cx);
    let insert = serde_json::json!({ "id": "edit.insert_at_cursor", "args": { "markdown": "Added." } });
    let r = ws.update_in(cx, |ws, window, cx| {
        let _t = crate::ai_journal::Applying::new(Some(session.turn()));
        ws.apply_call("run_command", &insert, crate::mcp::Asked::No, window, cx).map(|_| ())
    });
    assert_eq!(r, Err(crate::mcp_bridge::ELSEWHERE.to_string()));
    fake.hold(false);
}

/// Ollama in Live too: what was asked about one note, done after he has
/// opened another, doesn't land there.
#[gpui::test]
fn ollama_in_live_keeps_to_its_note(cx: &mut TestAppContext) {
    let (ws, cx, _fake, _dir) = open(cx, "live-ollama-cursor");
    write_meta(crate::ai_lock::TRUST_KEY, "edits");
    let [one, two] = ["one", "two"].map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("Body {t}."), cx));
    show(&ws, one, cx);
    let (_tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::Ollama;
            c.fake_ollama.push_back(rx);
        });
        ws.live_on = true;
        ws.dispatch_live_utterance("Add a table here".into(), cx);
    });
    let turn = ws.read_with(cx, |ws, cx| ws.chat.read(cx).journal_turn);
    show(&ws, two, cx);
    let insert = serde_json::json!({ "id": "edit.insert_at_cursor", "args": { "markdown": "Added." } });
    let r = ws.update_in(cx, |ws, window, cx| {
        let _t = crate::ai_journal::Applying::new(Some(turn));
        ws.apply_call("run_command", &insert, crate::mcp::Asked::No, window, cx).map(|_| ())
    });
    assert_eq!(r, Err(crate::mcp_bridge::ELSEWHERE.to_string()));
}

/// With "When I press Send", the word that sends is taken off once: words
/// that waited go as they were.
#[gpui::test]
fn what_waits_ends_in_send(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-due-send");
    live(&ws, &fake, cx);
    ws.update(cx, |ws, _| ws.live_pause = crate::live_pause::Pause::OnlyOnSend);
    fake.hold(true);
    say(&ws, "one", cx);
    fake.said(1, 1);
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    for _ in 0..2 {
        ws.update(cx, |ws, cx| {
            if ws.live_due.is_empty() {
                ws.set_agent_text("Tell me what to send, send", cx);
            }
            ws.commit_live_pending(cx);
        });
        assert!(field(&ws, cx).starts_with("Tell me what to send"), "{}", field(&ws, cx));
    }
    fake.hold(false);
}

/// A chat paused because the locks' check failed at launch: nothing of it
/// goes, in Live either, and the words stay.
#[gpui::test]
fn a_paused_chat_isn_t_continued(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-paused");
    live(&ws, &fake, cx);
    say(&ws, "My cat is called Miso.", cx);
    answered(&ws, cx);
    crate::persistence::with_conn(|c| crate::ai_lock::read_rule_failed_in(c));
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    say(&ws, "two", cx);
    crate::ai_lock::forget_failed_check();
    assert_eq!((fake.runs(), field(&ws, cx).as_str(), asked(&ws, cx).len()), (1, "two", 1));
    assert!(ws.read_with(cx, |ws, cx| !ws.live_on && matches!(ws.chat.read(cx).agent_log.last(), Some(Line::Error(t)) if t == crate::ai_lock::READ_RULE_UNSAVED)));
}

/// A lock's cut the chat hadn't caught: a Claude that knows what was
/// before it isn't asked again, and the new one isn't told.
#[gpui::test]
fn a_cut_ends_what_live_remembers(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-cut");
    live(&ws, &fake, cx);
    say(&ws, "My cat is called Miso.", cx);
    answered(&ws, cx);
    let (id, lines) = ws.read_with(cx, |ws, cx| (ws.chat.read(cx).current_chat.unwrap(), ws.chat.read(cx).agent_log.len()));
    crate::persistence::set_chat_cut(id, lines);
    say(&ws, "What's my cat called?", cx);
    let got = fake.said(2, 1).remove(0);
    assert!(!got.contains("Miso") && got.ends_with("What's my cat called?"), "{got}");
}

/// A locked note opened in Live: neither its text nor its title is told.
/// None open: "this note" is none, not the one before.
#[gpui::test]
fn a_locked_note_and_no_note(cx: &mut TestAppContext) {
    let (ws, cx, fake, _dir) = open(cx, "live-note-locked");
    let plain = note(&ws, "SYNC TEST plain", "Nothing much.", cx);
    let secret = note(&ws, "SYNC TEST zebrafish", "The code is 4711.", cx);
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[secret], true).unwrap());
    show(&ws, plain, cx);
    live(&ws, &fake, cx);
    show(&ws, secret, cx);
    say(&ws, "What's in this note?", cx);
    answered(&ws, cx);
    let got = fake.said(1, 1).remove(0);
    assert!(got.contains(crate::ai_lock::LOCKED_OPEN) && got.contains("no longer counts"), "{got}");
    assert!(!got.contains("4711") && !got.contains("zebrafish") && !got.contains(&secret.0.to_string()), "{got}");
    ws.update(cx, |ws, _| ws.current = None);
    say(&ws, "And in this note?", cx);
    answered(&ws, cx);
    let got = fake.said(1, 2).remove(1);
    assert!(got.contains("No note was open when this was said") && got.contains("ask which one") && !got.contains("# Current note"), "{got}");
}

/// A question that waited is answered by the model chosen when it goes.
#[gpui::test]
fn a_waiting_question_gets_the_model_chosen_since(cx: &mut TestAppContext) {
    use crate::chat::RunEvent;
    let (ws, cx, _fake, _dir) = open(cx, "live-model-waiting");
    let run = |cx: &mut VisualTestContext| {
        let (tx, rx) = async_channel::unbounded();
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
        tx
    };
    let (one, two) = (run(cx), run(cx));
    for text in ["one", "two"] {
        ws.update_in(cx, |ws, window, cx| {
            ws.set_agent_text(text, cx);
            ws.send_agent_message(window, cx);
        });
        cx.run_until_parked();
    }
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).claude_chosen.model.clone()), "", "the answer under way keeps its own");
    one.send_blocking(RunEvent::Claude(crate::agent_panel::ClaudeEvent::Delta("ok".into()))).unwrap();
    one.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx), ["one", "two"]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).claude_chosen.model.clone()), "opus");
    drop(two);
}

/// Ollama's rules name the open note, and are kept from turn to turn:
/// another note open, and they're made again, with the chat so far.
#[gpui::test]
fn ollama_is_told_of_the_note_open_now(cx: &mut TestAppContext) {
    let (ws, cx, _fake, _dir) = open(cx, "ollama-note");
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Ollama));
    let rivers = note(&ws, "SYNC TEST rivers", "The Nile floods.", cx);
    let stars = note(&ws, "SYNC TEST stars", "Vega is bright.", cx);
    let ask = |words: &str, cx: &mut VisualTestContext| {
        let (tx, rx) = async_channel::unbounded();
        ws.update_in(cx, |ws, window, cx| {
            ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx));
            ws.set_agent_text(words, cx);
            ws.send_agent_message(window, cx);
        });
        let sent = ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_history.clone());
        tx.send_blocking(crate::ollama::OllamaEvent::AssistantText("Yes.".into())).unwrap();
        // The turn hands its history back.
        tx.send_blocking(crate::ollama::OllamaEvent::Done(sent.clone())).unwrap();
        cx.run_until_parked();
        serde_json::to_string(&sent).unwrap()
    };
    show(&ws, rivers, cx);
    assert!(ask("What floods?", cx).contains("The Nile floods."));
    show(&ws, stars, cx);
    let sent = ask("Add this to this note.", cx);
    assert!(sent.contains("Vega is bright.") && sent.contains(&format!("id: {}", stars.0)), "{sent}");
    assert!(!sent.contains("The Nile floods.") && sent.contains("What floods?"), "the chat goes along, not the old note: {sent}");
}
