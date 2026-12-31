//! Questions sent while the AI is busy, in a whole `Workspace` with fake
//! runs, on a temporary library: nothing is sent anywhere.

use super::{Held, folder, forget_memory};
use crate::agent_panel::{ClaudeEvent, Line};
use crate::app::{Provider, Workspace};
use crate::chat::RunEvent;
use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, px, size};
use learning_skills_core::DocId;

type Run = async_channel::Sender<RunEvent>;

fn window(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
        cx.notify();
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.run_until_parked();
    (ws, cx)
}

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (Entity<Workspace>, &'a mut VisualTestContext, impl Sized + use<>) {
    let dir = crate::persistence::held_test_dir(name);
    let (ws, cx) = window(cx);
    (ws, cx, dir)
}

/// The next turn's run.
fn run(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Run {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    tx
}

fn send(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text(text, cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
}

fn answer(tx: &Run, cx: &mut VisualTestContext) {
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("ok".into()))).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
}

fn fail(tx: &Run, cx: &mut VisualTestContext) {
    tx.send_blocking(RunEvent::Err("claude failed".into())).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
}

fn asked(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::User(t) = l { Some(t.clone()) } else { None }).collect())
}

fn waits(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting().into_iter().map(|q| q.words).collect())
}

fn held(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Option<Held>> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting().into_iter().map(|q| q.held).collect())
}

fn field(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_text(cx))
}

fn click(cx: &mut VisualTestContext, what: &'static str) {
    let b = cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

fn hand(ws: &Entity<Workspace>, name: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.hand_over_bytes(name, b"made-up text", None, cx).unwrap()));
    cx.run_until_parked();
}

fn chips(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).attachments.as_ref().map(|a| a.waiting().map(|f| f.name.clone()).collect()).unwrap_or_default())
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

fn in_folder() -> usize {
    std::fs::read_dir(folder()).map(|d| d.count()).unwrap_or(0)
}

#[gpui::test]
fn they_go_one_by_one_in_order_and_once(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-order");
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    assert!(cx.debug_bounds("agent-stop").is_some() && cx.debug_bounds("agent-send").is_none(), "empty: Stop alone");
    ws.update(cx, |ws, cx| ws.set_agent_text("two", cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-stop").is_some() && cx.debug_bounds("agent-send").is_some(), "with words: both");
    click(cx, "agent-send");
    send(&ws, "three", cx);
    assert_eq!((asked(&ws, cx), waits(&ws, cx), field(&ws, cx)), (vec!["one".to_string()], vec!["two".to_string(), "three".into()], String::new()));
    assert!(cx.debug_bounds("waiting-0").is_some() && cx.debug_bounds("waiting-1").is_some() && cx.debug_bounds("waiting-held").is_none());
    let two = run(&ws, cx);
    answer(&one, cx);
    assert_eq!((asked(&ws, cx), waits(&ws, cx)), (vec!["one".into(), "two".into()], vec!["three".to_string()]), "the next, alone");
    let three = run(&ws, cx);
    answer(&two, cx);
    answer(&three, cx);
    assert_eq!((asked(&ws, cx), waits(&ws, cx)), (vec!["one".into(), "two".into(), "three".into()], vec![]));
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.len()), 3, "each went once");
    assert!(!ws.read_with(cx, |ws, cx| ws.chat.read(cx).busy()));
    assert_eq!(in_folder(), 0, "nothing is left on disk");
}

#[gpui::test]
fn two_windows_have_one_list_and_send_it_once(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-windows");
    let note = ws.read_with(cx, |ws, _| ws.current);
    let (_other, _) = cx.cx.add_window_view(|window, cx| Workspace::new_window_in(note, window, cx));
    cx.run_until_parked();
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    let _two = run(&ws, cx);
    answer(&one, cx);
    assert_eq!(asked(&ws, cx), ["one", "two"]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.len()), 2);
}

#[gpui::test]
fn stopped_or_failed_all_are_held_until_send(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-held");
    for why in [Held::Stopped, Held::Failed] {
        let before = asked(&ws, cx).len();
        let one = run(&ws, cx);
        send(&ws, "one", cx);
        send(&ws, "two", cx);
        send(&ws, "three", cx);
        if why == Held::Stopped {
            // The field is empty: Stop, the button.
            click(cx, "agent-stop");
        } else {
            fail(&one, cx);
        }
        assert_eq!(held(&ws, cx), [Some(why.clone()), Some(why.clone())]);
        assert_eq!(asked(&ws, cx).len(), before + 1, "nothing more went");
        // A new one goes at once; the held stay, also after a good answer.
        let new = run(&ws, cx);
        send(&ws, "new", cx);
        assert_eq!(asked(&ws, cx).last().unwrap(), "new");
        answer(&new, cx);
        assert_eq!(waits(&ws, cx), ["two", "three"], "still held");
        let two = run(&ws, cx);
        ws.update(cx, |ws, _| ws.agent_scroll.scroll_to_bottom());
        cx.run_until_parked();
        click(cx, "waiting-send");
        assert_eq!((asked(&ws, cx).last().unwrap().as_str(), waits(&ws, cx)), ("two", vec!["three".to_string()]), "the first starts");
        let three = run(&ws, cx);
        answer(&two, cx);
        answer(&three, cx);
        assert!(waits(&ws, cx).is_empty(), "and the rest follow");
    }
}

#[gpui::test]
fn the_words_say_why(_: &mut TestAppContext) {
    let says = [
        (Held::Stopped, "You stopped. Not sent yet."),
        (Held::Failed, "That didn\u{2019}t work. Not sent yet."),
        (Held::Limit, "Limit reached. Not sent yet."),
        (Held::Switched("Ollama".into()), "You chose Ollama. Not sent yet."),
        (Held::Live, "Live is on. Not sent yet."),
        (Held::Kept, "Not sent yet."),
    ];
    for (why, words) in says {
        assert_eq!(why.words(true), words);
    }
    assert_eq!(Held::Live.words(false), "Not sent yet.", "Live is over");
}

#[gpui::test]
fn the_plans_limit_says_so(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-limit");
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    one.send_blocking(RunEvent::Health { state: crate::claude_health::PanelState::Limit, structured: true }).unwrap();
    fail(&one, cx);
    assert_eq!(held(&ws, cx), [Some(Held::Limit)]);
}

#[gpui::test]
fn another_ai_gets_nothing_unasked(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-switch");
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    ws.update(cx, |ws, cx| ws.switch_provider_to(Provider::Ollama, cx));
    cx.run_until_parked();
    assert!(matches!(held(&ws, cx)[0], Some(Held::Switched(_))), "at once, while the old one answers");
    answer(&one, cx);
    assert_eq!(asked(&ws, cx), ["one"]);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent.is_empty()));
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent.len()), 1, "Send: the new one gets it");
}

#[gpui::test]
fn live_holds_them_until_send(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-live");
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    ws.update(cx, |ws, cx| {
        ws.live_on = true;
        cx.notify();
    });
    answer(&one, cx);
    assert_eq!((held(&ws, cx), asked(&ws, cx)), (vec![Some(Held::Live)], vec!["one".to_string()]));
    assert!(cx.debug_bounds("waiting-held").is_some() && cx.debug_bounds("waiting-send").is_none(), "no Send while Live is on");
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx), ["one"], "nor by itself after");
    assert!(cx.debug_bounds("waiting-send").is_some());
}

#[gpui::test]
fn change_puts_it_back_in_its_place(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-change");
    let other = note(&ws, "SYNC TEST other", "the other body", cx);
    let draft = note(&ws, "SYNC TEST draft", "the draft body", cx);
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    ws.update_in(cx, |ws, window, cx| ws.ask_about(other, window, cx));
    send(&ws, "two", cx);
    assert!(chips(&ws, cx).is_empty() && ws.read_with(cx, |ws, _| ws.asking_about.is_empty()), "they went with it");
    send(&ws, "three", cx);
    // Something being typed, with a file and a note of its own.
    hand(&ws, "draft.txt", cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.ask_about(draft, window, cx);
        ws.set_agent_text("being typed", cx);
    });
    cx.run_until_parked();
    let titles = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.asking_about.iter().map(|a| a.title.clone()).collect::<Vec<_>>());
    for escape in [true, false] {
        click(cx, "waiting-change-0");
        assert_eq!((field(&ws, cx), chips(&ws, cx), titles(cx)), ("two".to_string(), vec!["two.txt".to_string()], vec!["SYNC TEST other".to_string()]));
        assert!(cx.debug_bounds("waiting-change-0").is_none(), "it says it's being changed");
        assert!(ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window)), "the field has the keys");
        cx.simulate_input("changed");
        if escape {
            cx.simulate_keystrokes("escape");
        } else {
            ws.update(cx, |ws, cx| ws.set_agent_text("two, changed", cx));
            cx.simulate_keystrokes("enter");
        }
        cx.run_until_parked();
        assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).busy()), "the AI goes on");
        assert_eq!(waits(&ws, cx), [if escape { "two" } else { "two, changed" }, "three"]);
        assert_eq!((field(&ws, cx), chips(&ws, cx), titles(cx)), ("being typed".to_string(), vec!["draft.txt".to_string()], vec!["SYNC TEST draft".to_string()]), "what was being typed is back");
    }
    // Sent with its own file and note, not those in the field.
    let _two = run(&ws, cx);
    answer(&one, cx);
    let prompt = ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.last().unwrap().clone());
    assert!(prompt.contains("two.txt") && prompt.contains("the other body"), "{prompt}");
    assert!(!prompt.contains("draft.txt") && !prompt.contains("the draft body"), "{prompt}");
    assert_eq!((field(&ws, cx), chips(&ws, cx)), ("being typed".to_string(), vec!["draft.txt".to_string()]));
}

#[gpui::test]
fn its_turn_comes_while_its_changed(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-turn");
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    send(&ws, "three", cx);
    click(cx, "waiting-change-0");
    answer(&one, cx);
    assert_eq!((asked(&ws, cx), waits(&ws, cx).len()), (vec!["one".to_string()], 2), "the later one waits for it");
    let two = run(&ws, cx);
    send(&ws, "two, changed", cx);
    assert_eq!(asked(&ws, cx), ["one", "two, changed"], "back, it goes at once");
    let _three = run(&ws, cx);
    answer(&two, cx);
    assert_eq!(asked(&ws, cx).last().unwrap(), "three");
}

#[gpui::test]
fn remove_takes_it_and_its_file_away(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-remove");
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    send(&ws, "two", cx);
    assert_eq!(in_folder(), 2, "the list and the file");
    send(&ws, "three", cx);
    click(cx, "waiting-remove-0");
    assert_eq!((waits(&ws, cx), in_folder()), (vec!["three".to_string()], 1));
    let _three = run(&ws, cx);
    answer(&one, cx);
    assert_eq!(asked(&ws, cx), ["one", "three"]);
}

#[gpui::test]
fn a_locked_or_deleted_note_holds_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-gone");
    let other = note(&ws, "SYNC TEST other", "the other body", cx);
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    ws.update_in(cx, |ws, window, cx| ws.ask_about(other, window, cx));
    send(&ws, "two", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(other)));
    answer(&one, cx);
    assert_eq!(asked(&ws, cx), ["one"], "never without it");
    let why = held(&ws, cx)[0].clone().unwrap().words(false);
    assert_eq!(why, "\u{201C}SYNC TEST other\u{201D} was deleted. Not sent yet.");
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    assert_eq!((asked(&ws, cx).len(), waits(&ws, cx).len()), (1, 1), "nor by Send");
}

#[gpui::test]
fn a_note_deleted_for_good_leaves_no_text(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-for-good");
    let other = note(&ws, "SYNC TEST secret title", "SYNC TEST secret body", cx);
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    let uid = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(other).unwrap().to_string());
    ws.update(cx, |ws, _| ws.asking_about.push(crate::ask_about::About { uid: uid.clone(), title: "SYNC TEST secret title".into(), part: Some("SYNC TEST secret body".into()), links: None }));
    send(&ws, "my own words", cx);
    let kept = || std::fs::read_to_string(folder().join(super::LIST)).unwrap();
    assert!(kept().contains("secret body"));
    crate::ai_journal::forget_for_good(&[crate::trash_ui::uid_of(other).unwrap()], &[other]);
    assert!(!kept().contains("secret") && kept().contains("my own words"), "{}", kept());
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting()).remove(0);
    assert!(!format!("{q:?}").contains("secret"));
}

#[gpui::test]
fn they_stay_with_their_chat_and_after_a_restart_are_held(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-restart");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    send(&ws, "two", cx);
    let id = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).expect("saved");
    click(cx, "agent-stop");
    // Not in the chat as it's kept, nor in what's copied.
    assert!(!format!("{:?}", crate::persistence::load_chat(id)).contains("two"));
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.new_chat(cx)));
    cx.run_until_parked();
    assert!(waits(&ws, cx).is_empty(), "another chat has none");
    forget_memory();
    ws.update_in(cx, |ws, window, cx| ws.open_chat(id, window, cx));
    cx.run_until_parked();
    assert_eq!((waits(&ws, cx), held(&ws, cx)), (vec!["two".to_string()], vec![Some(Held::Kept)]));
    let two = run(&ws, cx);
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    let prompt = ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.last().unwrap().clone());
    assert!(prompt.contains("two.txt"), "its file too: {prompt}");
    answer(&two, cx);
    assert_eq!(in_folder(), 0);
}

#[gpui::test]
fn they_go_with_their_chat(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-chat-gone");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    send(&ws, "two", cx);
    let id = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).unwrap();
    click(cx, "agent-stop");
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.delete_chat(id, cx)));
    cx.run_until_parked();
    assert_eq!(in_folder(), 0);
    forget_memory();
    assert!(super::of(id).is_empty());
}

#[gpui::test]
fn a_change_ends_when_another_chat_is_shown(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-change-chat");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    let id = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).unwrap();
    click(cx, "agent-stop");
    ws.update(cx, |ws, cx| ws.set_agent_text("being typed", cx));
    click(cx, "waiting-change-0");
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.new_chat(cx)));
    cx.run_until_parked();
    assert_eq!(field(&ws, cx), "being typed");
    ws.update_in(cx, |ws, window, cx| ws.open_chat(id, window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting().iter().all(|q| !q.changing)));
    assert_eq!(waits(&ws, cx), ["two"]);
}

/// In the narrowest panel, in both layouts, nothing goes past its edges.
#[gpui::test]
fn they_fit_the_narrowest_panel(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-narrow");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "a-file-with-quite-a-long-name-that-doesnt-fit-in-one-line-of-the-narrowest-panel.txt", cx);
    send(&ws, "a question with enough words to need a second line, and then some more, also in the narrowest panel", cx);
    for layout in [crate::theme::Layout::Floating, crate::theme::Layout::Flat] {
        crate::theme::set_layout(layout);
        ws.update(cx, |ws, cx| {
            ws.agent_width = crate::agent_panel::AGENT_MIN_W;
            cx.notify();
        });
        cx.run_until_parked();
        let panel = cx.debug_bounds("agent-panel").unwrap();
        for part in ["waiting-0", "waiting-under-0", "agent-stop"] {
            let b = cx.debug_bounds(part).unwrap_or_else(|| panic!("no {part}"));
            assert!(b.left() >= panel.left() && b.right() <= panel.right(), "{layout:?} {part}: {b:?} in {panel:?}");
        }
    }
    crate::theme::set_layout(crate::theme::Layout::Floating);
}

/// While one is changed here another window sends nothing and says so: the
/// question's files, and those put aside here, go with no other message.
#[gpui::test]
fn another_window_waits_while_one_is_changed(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-other-window");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    send(&ws, "two", cx);
    hand(&ws, "draft.txt", cx);
    ws.update(cx, |ws, cx| ws.set_agent_text("a draft", cx));
    click(cx, "waiting-change-0");
    ws.update(cx, |ws, cx| ws.set_agent_text("two, changed", cx));
    let note = ws.read_with(cx, |ws, _| ws.current);
    let (other, ocx) = cx.cx.add_window_view(|window, cx| Workspace::new_window_in(note, window, cx));
    send(&other, "from the other window", ocx);
    assert_eq!(field(&other, ocx), "from the other window", "its words stay");
    assert_eq!(other.read_with(ocx, |ws, cx| ws.editor.read(cx).notice_text()).as_deref(), Some(super::CHANGED_ELSEWHERE));
    let id = ws.read_with(ocx, |ws, cx| ws.chat.read(cx).waiting()[0].id);
    other.update_in(ocx, |ws, window, cx| {
        ws.change_waiting(id, window, cx);
        assert!(ws.changing.is_none());
        ws.toggle_live(window, cx);
        assert!(!ws.live_on);
        // Its answers would be typed where the question is.
        ws.start_quiz(cx);
        assert!(ws.chat.read(cx).quiz.is_none());
    });
    ws.update_in(ocx, |ws, _, cx| ws.put_change_back(cx));
    ocx.run_until_parked();
    let list = ws.read_with(ocx, |ws, cx| ws.chat.read(cx).waiting());
    assert_eq!(list.iter().map(|q| (q.words.as_str(), q.files[0].name.as_str(), q.changing)).collect::<Vec<_>>(), [("two, changed", "two.txt", false)]);
    assert_eq!((field(&ws, ocx), chips(&ws, ocx)), ("a draft".to_string(), vec!["draft.txt".to_string()]));
}

/// The same chat shown again (a question from the iPhone): the change goes
/// on. A lock's cut empties the chat's files: the question keeps its own.
#[gpui::test]
fn a_change_lives_through_the_same_chat_and_a_cut(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-same-chat");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    send(&ws, "two", cx);
    click(cx, "waiting-change-0");
    ws.update(cx, |ws, cx| {
        ws.set_agent_text("two, changed", cx);
        ws.chat.update(cx, |c, cx| {
            c.shown += 1;
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!((field(&ws, cx), chips(&ws, cx)), ("two, changed".to_string(), vec!["two.txt".to_string()]));
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.drop_files()));
    send(&ws, "two, changed", cx);
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting()).remove(0);
    assert_eq!((q.words.as_str(), q.files.len()), ("two, changed", 1));
}

#[gpui::test]
fn the_open_note_deleted_since_holds_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-open-gone");
    let id = note(&ws, "SYNC TEST open", "body", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    send(&ws, "summarise this note", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(id)));
    answer(&one, cx);
    assert_eq!(asked(&ws, cx), ["one"]);
    assert_eq!(held(&ws, cx)[0].clone().unwrap().words(false), "The note that was open was deleted. Not sent yet.");
}

/// A list that can't be read is put aside whole, and its files stay.
#[test]
fn a_list_that_cant_be_read_is_kept_aside() {
    let _dir = crate::persistence::held_test_dir("wait-aside");
    std::fs::create_dir_all(folder()).unwrap();
    let copy = folder().join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::write(&copy, "x").unwrap();
    std::fs::write(folder().join(super::LIST), r#"{"version":1,"chats":{"3":[{"words":7}]}}"#).unwrap();
    for _ in 0..2 {
        forget_memory();
        assert!(super::of(3).is_empty());
        assert!(copy.exists() && super::asides(&folder()).len() == 1);
    }
    super::forget_asides();
    forget_memory();
    super::of(3);
    assert!(!copy.exists(), "then nothing names it");
}

/// Its file came from a note that's deleted since: Change opens it without
/// that file and says so, and then it can be sent.
#[gpui::test]
fn a_deleted_notes_file_doesnt_lock_the_question(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-file-gone");
    let other = note(&ws, "SYNC TEST other", "body", cx);
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    for (name, from) in [("mine.txt", None), ("theirs.txt", Some(other))] {
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.files().unwrap().hand_over_bytes(name, b"x", from).unwrap()));
    }
    send(&ws, "two", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(other)));
    answer(&one, cx);
    assert_eq!(asked(&ws, cx), ["one"]);
    click(cx, "waiting-change-0");
    assert_eq!((field(&ws, cx), chips(&ws, cx)), ("two".to_string(), vec!["mine.txt".to_string()]));
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).file_refusals.clone()), [super::NOTE_GONE]);
    let two = run(&ws, cx);
    send(&ws, "two", cx);
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    assert_eq!((asked(&ws, cx).len(), waits(&ws, cx).len()), (2, 0));
    drop(two);
}

/// Esc takes only the question's own files away: one handed over since
/// stays for the next message.
#[gpui::test]
fn esc_leaves_a_file_handed_over_since(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-esc-file");
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    hand(&ws, "two.txt", cx);
    send(&ws, "two", cx);
    click(cx, "waiting-change-0");
    hand(&ws, "new.txt", cx);
    ws.update(cx, |ws, cx| ws.cancel_change(cx));
    cx.run_until_parked();
    assert_eq!(chips(&ws, cx), ["new.txt"]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting())[0].files.len(), 1);
}

/// Ollama's answer shows while it's written: stopped, failed or left for
/// another AI in the middle of it, what waits says why, and isn't sent.
#[gpui::test]
fn an_ollama_answer_cut_short_holds_them(cx: &mut TestAppContext) {
    use crate::{ollama::{OllamaEvent, Phase}, settings_overlay::SettingsHost as _};
    let (ws, cx, _dir) = open(cx, "wait-ollama");
    for how in ["stopped", "failed", "cut off", "another", "silent", "whole"] {
        ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
        cx.run_until_parked();
        let before = ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent.len());
        let (tx, rx) = async_channel::unbounded();
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| {
            c.provider = Provider::Ollama;
            c.fake_ollama.push_back(rx);
        }));
        send(&ws, "one", cx);
        send(&ws, "two", cx);
        tx.send_blocking(OllamaEvent::Phase(Phase::Thinking)).unwrap();
        if how != "silent" {
            tx.send_blocking(OllamaEvent::AssistantText("Half an ans".into())).unwrap();
        }
        cx.run_until_parked();
        let next = ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent.len());
        assert_eq!((next - before, waits(&ws, cx)), (1, vec!["two".to_string()]), "{how}: it waits while it's written");
        match how {
            "stopped" => click(cx, "agent-stop"),
            "another" => {
                ws.update_in(cx, |ws, window, cx| ws.apply_setting(&crate::settings::Change::Provider(Provider::Claude), window, cx));
                cx.run_until_parked();
            }
            "failed" | "silent" => tx.send_blocking(OllamaEvent::Error("It stopped answering.".into())).unwrap(),
            "cut off" => tx.send_blocking(OllamaEvent::ErrorWithDetails("The answer broke off.".into(), "raw".into())).unwrap(),
            _ => {}
        }
        let _ = tx.send_blocking(OllamaEvent::Done(Vec::new()));
        cx.run_until_parked();
        let why = held(&ws, cx);
        let right = match how {
            "stopped" => why == [Some(Held::Stopped)],
            "another" => matches!(&why[..], [Some(Held::Switched(_))]),
            "whole" => ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent.len()) == before + 2,
            _ => why == [Some(Held::Failed)],
        };
        assert!(right, "{how}: {why:?}");
    }
}

/// Its file's note is deleted for good: the file goes, and the question
/// says so and doesn't go by itself.
#[gpui::test]
fn without_its_file_it_doesnt_go_by_itself(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-file-for-good");
    let other = note(&ws, "SYNC TEST other", "body", cx);
    let uid = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(other).unwrap().to_string());
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.files().unwrap().hand_over_bytes("theirs.txt", b"x", Some(other)).unwrap()));
    send(&ws, "two", cx);
    send(&ws, "three, about the same", cx);
    assert_eq!(in_folder(), 2, "the list and its file");
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(other)));
    for _ in 0..2 {
        super::forget_notes(|u| u == uid);
        assert_eq!(held(&ws, cx), [Some(Held::Note(super::NOTE_GONE.into())), Some(Held::Kept)], "nor does the next go ahead of it");
    }
    assert_eq!(in_folder(), 1);
    answer(&one, cx);
    assert_eq!((asked(&ws, cx).len(), waits(&ws, cx).len()), (1, 2));
}

/// Deleted for good while it's in the field: nothing of the note is
/// written again.
#[gpui::test]
fn a_change_writes_nothing_of_a_deleted_note(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-change-for-good");
    let other = note(&ws, "SYNC TEST secret title", "SYNC TEST secret body", cx);
    let _one = run(&ws, cx);
    send(&ws, "one", cx);
    let uid = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(other).unwrap().to_string());
    ws.update(cx, |ws, _| ws.asking_about.push(crate::ask_about::About { uid: uid.clone(), title: "SYNC TEST secret title".into(), part: Some("SYNC TEST secret body".into()), links: None }));
    send(&ws, "my own words", cx);
    click(cx, "waiting-change-0");
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(other)));
    crate::ai_journal::forget_for_good(&[crate::trash_ui::uid_of(other).unwrap()], &[other]);
    ws.update(cx, |ws, cx| ws.settle_change(cx));
    let kept = std::fs::read_to_string(folder().join(super::LIST)).unwrap();
    assert!(!kept.contains("secret") && kept.contains("my own words"), "{kept}");
}

fn shown_at(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (f32, f32, bool) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    let last = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::User(_))).unwrap());
    ws.read_with(cx, |ws, _| {
        let s = &ws.agent_scroll;
        let first = ws.sent.bubble(0).get().unwrap().top() - s.bounds().top();
        let asked = ws.sent.bubble(last).get().unwrap().top() - s.bounds().top();
        (f32::from(first), f32::from(asked), s.max_offset().y + s.offset().y <= px(1.))
    })
}

fn text(tx: &Run, lines: usize, cx: &mut VisualTestContext) {
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("SYNC TEST a line.\n\n".repeat(lines)))).unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
}

/// A waiting question's turn comes: the chat doesn't jump, short or long.
/// The end is followed until the question is at the top, and no further.
/// So for the next one waiting.
#[gpui::test]
fn its_turn_moves_nothing(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-no-jump");
    let (one, two, three) = (run(&ws, cx), run(&ws, cx), run(&ws, cx));
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    send(&ws, "three", cx);
    text(&one, 2, cx);
    let before = shown_at(&ws, cx).0;
    one.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx), ["one", "two"]);
    let (first, second, _) = shown_at(&ws, cx);
    assert_eq!(first, before, "nothing moved");
    assert!(second > first + 60., "nor is it at the top: {second}");
    let mut top = second;
    for _ in 0..30 {
        text(&two, 2, cx);
        let (_, now, end) = shown_at(&ws, cx);
        assert!(now <= top, "only up, as the answer grows");
        assert!(now >= 14. && (end || now == 14.), "the end in view until it's at the top: {now} {end}");
        top = now;
    }
    assert_eq!(top, 14., "there it stops");
    // At the end again: the next one's turn moves nothing either.
    click(cx, "agent-to-bottom");
    let before = shown_at(&ws, cx);
    assert!(before.2);
    let waited = cx.debug_bounds("waiting-0").unwrap().top();
    two.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx).len(), 3);
    let (_, third, end) = shown_at(&ws, cx);
    let room = cx.debug_bounds("agent-scroll").unwrap();
    // (The line that it's working came under it.)
    let moved = f32::from(waited - room.top()) - third;
    assert!((0. ..40.).contains(&moved) && end, "{moved}");
    // A wider panel: the text above it takes less room, and it's held.
    text(&three, 60, cx);
    assert_eq!(shown_at(&ws, cx).1, 14.);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_width(crate::agent_panel::AGENT_MAX_W, window, false);
        cx.notify();
    });
    cx.run_until_parked();
    let last = ws.read_with(cx, |ws, _| ws.sent.bubble(4).get().unwrap());
    assert_eq!(last.top() - cx.debug_bounds("agent-scroll").unwrap().top(), px(14.));
    drop(three);
}

/// Scrolled up to read: its turn comes, it's answered, and nothing moves.
/// "Send" on a held one puts it at the top, as one sent from the field.
#[gpui::test]
fn reading_above_nothing_moves_and_send_goes_to_the_top(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-reading");
    let (one, two, three) = (run(&ws, cx), run(&ws, cx), run(&ws, cx));
    send(&ws, "one", cx);
    send(&ws, "two", cx);
    text(&one, 60, cx);
    shown_at(&ws, cx);
    ws.update(cx, |ws, _| ws.move_chat(px(400.)));
    let before = shown_at(&ws, cx);
    assert!(!before.2);
    one.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    text(&two, 60, cx);
    assert_eq!(asked(&ws, cx), ["one", "two"]);
    assert_eq!(shown_at(&ws, cx).0, before.0, "nothing moved");
    send(&ws, "three", cx);
    fail(&two, cx);
    assert_eq!(held(&ws, cx), [Some(Held::Failed)]);
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx).last().unwrap(), "three");
    assert_eq!(shown_at(&ws, cx).1, 14., "at the top");
    drop(three);
}

/// One question waiting about a selection of each of `ids`, each with a
/// file given from that note; the run it waits for. `converted`: the chats
/// as sync has them.
fn asked_about(ws: &Entity<Workspace>, ids: &[DocId], converted: bool, cx: &mut VisualTestContext) -> Run {
    if converted {
        crate::persistence::with_conn(|c| _ = learning_skills_store::chat::migrate_chat_sync(c).unwrap());
    }
    let one = run(ws, cx);
    send(ws, "one", cx);
    for &id in ids {
        let (uid, title) = ws.read_with(cx, |ws, cx| (ws.lib(cx).slug(id).unwrap().to_string(), ws.lib(cx).get(id).unwrap().title.text.clone()));
        ws.update(cx, |ws, cx| {
            ws.asking_about.push(crate::ask_about::About { part: Some(format!("selected in {title}")), uid, title: title.clone(), links: None });
            ws.chat.update(cx, |c, _| c.files().unwrap().hand_over_bytes("theirs.txt", b"x", Some(id)).unwrap());
        });
        send(ws, &format!("asked of {title}"), cx);
    }
    assert_eq!(waits(ws, cx).len(), ids.len());
    one
}

fn kept_list() -> String {
    std::fs::read_to_string(folder().join(super::LIST)).unwrap()
}

/// Deleted for good as the app does it: here with Deleted Notes off, or
/// Deleted Notes emptied. Its text goes; the other note's stays.
fn goes_for_good(name: &str, converted: bool, emptied: bool, cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, name);
    let (gone, stays) = (note(&ws, "SYNC TEST gone", "body", cx), note(&ws, "SYNC TEST stays", "body", cx));
    let _one = asked_about(&ws, &[gone, stays], converted, cx);
    crate::persistence::write_meta(crate::trash_ui::SWITCH, if emptied { "1" } else { "0" });
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[gone], window, cx));
    if emptied {
        assert!(kept_list().contains("selected in SYNC TEST gone"), "in Deleted Notes it can come back");
        let shown: Vec<(String, String)> = crate::trash_ui::rows().into_iter().flat_map(|r| r.shown).collect();
        assert_eq!(shown.len(), 1);
        assert_eq!(crate::trash_ui::empty(&shown).unwrap(), learning_skills_store::trash::Emptied::Done);
        crate::ai_journal::forget_for_good(&shown.into_iter().map(|(u, _)| u).collect::<Vec<_>>(), &[]);
    }
    let kept = kept_list();
    assert!(!kept.contains("selected in SYNC TEST gone"), "{kept}");
    assert!(kept.contains("asked of SYNC TEST gone"), "his own words stay");
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting());
    assert_eq!((q[0].about[0].title.as_str(), q[0].files.len()), (super::GONE, 0));
    assert_eq!((q[1].about[0].part.as_deref(), q[1].files.len()), (Some("selected in SYNC TEST stays"), 1));
}

#[gpui::test]
fn a_real_delete_for_good_leaves_no_text(cx: &mut TestAppContext) {
    goes_for_good("wait-ids-off", false, false, cx);
}

#[gpui::test]
fn a_real_delete_for_good_leaves_no_text_converted(cx: &mut TestAppContext) {
    goes_for_good("wait-ids-off-conv", true, false, cx);
}

#[gpui::test]
fn emptying_deleted_notes_leaves_no_text(cx: &mut TestAppContext) {
    goes_for_good("wait-ids-empty", false, true, cx);
}

#[gpui::test]
fn emptying_deleted_notes_leaves_no_text_converted(cx: &mut TestAppContext) {
    goes_for_good("wait-ids-empty-conv", true, true, cx);
}

/// A note deleted on another device, Deleted Notes off here: its text goes,
/// and a question about another note goes out with its own selection and
/// file, not with that whole note.
fn a_round_deletes(name: &str, converted: bool, cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, name);
    let (stays, gone) = (note(&ws, "SYNC TEST stays", "the rest of the note", cx), note(&ws, "SYNC TEST gone", "body", cx));
    let one = asked_about(&ws, &[stays, gone], converted, cx);
    crate::persistence::write_meta(crate::trash_ui::SWITCH, "0");
    let mut disk = crate::persistence::load().unwrap();
    disk.remove(gone);
    crate::persistence::save_changes(&mut disk);
    ws.update(cx, |ws, cx| ws.after_phone_sync(crate::phone::Round { changed: true, ..Default::default() }, cx));
    cx.run_until_parked();
    let kept = kept_list();
    assert!(!kept.contains("selected in SYNC TEST gone"), "{kept}");
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting());
    let two = run(&ws, cx);
    answer(&one, cx);
    let prompt = ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.last().unwrap().clone());
    let seen = (q[0].about[0].part.clone(), q[0].files.len(), prompt.contains("asked of SYNC TEST stays"), prompt.contains("selected in SYNC TEST stays"), prompt.contains("the rest of the note"));
    assert_eq!(seen, (Some("selected in SYNC TEST stays".to_string()), 1, true, true, false), "its selection, its file, sent, with the selection, without the rest");
    drop(two);
}

#[gpui::test]
fn a_delete_by_sync_leaves_other_notes_questions_alone(cx: &mut TestAppContext) {
    a_round_deletes("wait-ids-round", false, cx);
}

#[gpui::test]
fn a_delete_by_sync_leaves_other_notes_questions_alone_converted(cx: &mut TestAppContext) {
    a_round_deletes("wait-ids-round-conv", true, cx);
}

/// It came back while "Empty Deleted Notes?" was open: it isn't deleted,
/// and its question keeps everything.
#[gpui::test]
fn emptying_leaves_a_note_that_came_back_alone(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-came-back");
    let (back, gone) = (note(&ws, "SYNC TEST back", "body", cx), note(&ws, "SYNC TEST gone", "body", cx));
    let _one = asked_about(&ws, &[back, gone], true, cx);
    let uid = crate::trash_ui::uid_of(back).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[back, gone], window, cx));
    cx.dispatch_action(crate::trash_panel::OpenDeletedNotes);
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.empty_trash(window, cx));
    cx.run_until_parked();
    crate::trash_ui::restore(&uid).unwrap();
    cx.simulate_prompt_answer("Empty");
    cx.run_until_parked();
    assert!(crate::trash_ui::rows().is_empty(), "emptied");
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting());
    assert_eq!((q[0].about[0].part.as_deref(), q[0].files.len()), (Some("selected in SYNC TEST back"), 1));
    assert_eq!((q[1].about[0].part.as_deref(), q[1].files.len()), (None, 0), "the other did go");
}

/// Every note it would empty came back meanwhile: nothing is deleted, so a
/// list kept aside stays.
#[gpui::test]
fn emptying_nothing_keeps_a_list_kept_aside(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-aside-stays");
    let back = note(&ws, "SYNC TEST back", "body", cx);
    let uid = crate::trash_ui::uid_of(back).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[back], window, cx));
    std::fs::create_dir_all(super::folder()).unwrap();
    let aside = super::folder().join(format!("{}1.json", super::ASIDE));
    std::fs::write(&aside, "his words").unwrap();
    cx.dispatch_action(crate::trash_panel::OpenDeletedNotes);
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.empty_trash(window, cx));
    cx.run_until_parked();
    crate::trash_ui::restore(&uid).unwrap();
    cx.simulate_prompt_answer("Empty");
    cx.run_until_parked();
    assert!(aside.exists());
}

/// An old slug that's another note's now: the deleted one takes nothing of
/// that note's with it.
#[gpui::test]
fn a_slug_another_note_has_now_is_that_notes(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-slug-taken");
    let (gone, stays) = (note(&ws, "SYNC TEST gone", "body", cx), note(&ws, "SYNC TEST stays", "body", cx));
    let _one = asked_about(&ws, &[stays], true, cx);
    let uid = crate::trash_ui::uid_of(gone).unwrap();
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(stays).unwrap().to_string());
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[gone], window, cx));
    crate::persistence::with_conn(|c| assert_eq!(c.execute("UPDATE note_sync SET slug = ?1 WHERE uid = ?2 AND deleted = 1", [&slug, &uid]).unwrap(), 1));
    super::forget_notes_of(&[uid]);
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting()).remove(0);
    assert_eq!((q.about[0].part.as_deref(), q.files.len()), (Some("selected in SYNC TEST stays"), 1));
}

/// A question about a selection with a link to a note that's locked while
/// it waits: held, and it says why. Unlocked again, Send sends it.
#[gpui::test]
fn a_link_to_a_note_locked_since_holds_the_question(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-link-locked");
    let secret = note(&ws, "SYNC TEST secret", "body", cx);
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(secret).unwrap().to_string());
    let from = note(&ws, "SYNC TEST from", &format!("Read [[{slug}|SYNC TEST secret]] first."), cx);
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(from, window, cx));
    cx.run_until_parked();
    let picked = ws.read_with(cx, |ws, cx| {
        let d = ws.lib(cx).get(from).unwrap();
        // It ends inside the link's words.
        crate::editor::Picked::Text(vec![(d.blocks[0].text.clone(), 0..14)])
    });
    ws.update_in(cx, |ws, window, cx| ws.ask_about_selection(from, picked, window, cx));
    send(&ws, "two", cx);
    let set = |on: bool| crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[secret], on).unwrap());
    set(true);
    answer(&one, cx);
    let why = || Some("The text from \u{201C}SYNC TEST from\u{201D} has a link to \u{201C}SYNC TEST secret\u{201D}, which is locked from AI now. Not sent yet.".to_string());
    let said = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| held(ws, cx)[0].clone().map(|h| h.words(false));
    assert_eq!((asked(&ws, cx).len(), said(&ws, cx)), (1, why()));
    assert!(!kept_list().contains("links"), "saved as before: {}", kept_list());
    set(false);
    let two = run(&ws, cx);
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    assert_eq!(asked(&ws, cx).len(), 2, "unlocked again");
    answer(&two, cx);
}

/// The same after a restart, when the links it had aren't known any more:
/// it goes only if the AI may see every line of it in the note now.
#[gpui::test]
fn after_a_restart_a_selection_goes_only_if_the_note_still_shows_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-link-restart");
    let (hidden, secret, else_) = (note(&ws, "SYNC TEST hidden", "body", cx), note(&ws, "SYNC TEST secret", "body", cx), note(&ws, "SYNC TEST else", "body", cx));
    let slug = |id| ws.read_with(cx, |ws, cx| ws.lib(cx).slug(id).unwrap().to_string());
    let (h, s) = (slug(hidden), slug(secret));
    let body = format!("Boil the water.\n\nSee [[{h}|SYNC TEST hidden]] and [[{s}|SYNC TEST secret]] too.\n\n| a | b |\n| --- | --- |\n| [[{s}\\|SYNC TEST secret]] | [[{h}\\|SYNC TEST hidden]] |");
    let from = note(&ws, "SYNC TEST from", &body, cx);
    let set = |id, on: bool| crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], on).unwrap());
    set(hidden, true);
    let blocks = ws.read_with(cx, |ws, cx| ws.lib(cx).get(from).unwrap().blocks.clone());
    // A line without a link; one that ends inside a link's words, after a
    // link hidden already; a whole table.
    let to = blocks[1].text.text.find("SYNC TEST secret").unwrap() + 11;
    let picks = [
        crate::editor::Picked::Text(vec![(blocks[0].text.clone(), 0..15)]),
        crate::editor::Picked::Text(vec![(blocks[1].text.clone(), 0..to)]),
        crate::editor::Picked::Blocks(vec![blocks[2].clone()]),
    ];
    let one = run(&ws, cx);
    send(&ws, "one", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(else_, window, cx));
    for (i, p) in picks.into_iter().enumerate() {
        ws.update_in(cx, |ws, window, cx| ws.ask_about_selection(from, p, window, cx));
        send(&ws, &format!("about {i}"), cx);
    }
    assert_eq!(waits(&ws, cx).len(), 3);
    click(cx, "agent-stop");
    drop(one);
    forget_memory();
    let all = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting());
    let goes = |i: usize, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| crate::ask_about::locked_link(ws.lib(cx), &all[i].about[0]));
    assert!((0..3).all(|i| goes(i, cx).is_none()), "nothing was locked since: {:?}", [goes(0, cx), goes(1, cx), goes(2, cx)]);
    // The hidden link in the table had another number then.
    let mut table = all[2].about[0].clone();
    let part = table.part.take().unwrap();
    let at = part.find("link not shown ").unwrap() + "link not shown ".len();
    let end = at + part[at..].find(|c: char| !c.is_ascii_digit() && c != '-').unwrap();
    table.part = Some(format!("{}98765{}", &part[..at], &part[end..]));
    assert_eq!(ws.read_with(cx, |ws, cx| crate::ask_about::locked_link(ws.lib(cx), &table)), None);
    set(secret, true);
    let why = Some("The text from \u{201C}SYNC TEST from\u{201D} may have a link to a note that\u{2019}s locked from AI now".to_string());
    assert_eq!([goes(0, cx), goes(1, cx), goes(2, cx)], [None, why.clone(), why.clone()]);
    // Locked, then deleted: no less.
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[secret], window, cx));
    assert_eq!([goes(0, cx), goes(1, cx), goes(2, cx)], [None, why.clone(), why.clone()]);
    // The note has other words now: it can't be told.
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.get_mut(from).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("Other words.")));
    assert_eq!(goes(0, cx), why);
}

/// A link's words that are only digits, right after a link hidden already,
/// aren't taken for that one's number.
#[gpui::test]
fn after_a_restart_a_date_after_a_hidden_link_isnt_its_number(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "wait-link-date");
    let (hidden, day) = (note(&ws, "SYNC TEST hidden", "body", cx), note(&ws, "2024-12-01", "body", cx));
    let slug = |id| ws.read_with(cx, |ws, cx| ws.lib(cx).slug(id).unwrap().to_string());
    let from = note(&ws, "SYNC TEST from", &format!("[[{}|SYNC TEST hidden]] [[{}|2024-12-01]]", slug(hidden), slug(day)), cx);
    let set = |id| crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], true).unwrap());
    set(hidden);
    let uid = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(from).unwrap().to_string());
    let about = crate::ask_about::About { uid, title: "SYNC TEST from".into(), part: Some("a link not shown 2024-12-01".into()), links: None };
    let held = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| crate::ask_about::locked_link(ws.lib(cx), &about).is_some());
    assert!(!held(cx), "the day isn't locked");
    set(day);
    assert!(held(cx));
}
