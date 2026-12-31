//! Ask About This Note, in a whole `Workspace` on a temporary library with
//! fake runs: nothing is sent anywhere.

use super::{MAX_CHARS, MAX_NOTES, TOO_LONG, TOO_MANY};
use crate::agent_panel::{ClaudeEvent, Line};
use crate::chat::RunEvent;
use crate::app::{Provider, Workspace};
use crate::ollama::OllamaEvent;
use gpui::{Anchor, Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px};
use learning_skills_core::DocId;
use learning_skills_core::format::markdown::from_markdown;

fn guard(name: &str) -> impl Sized {
    crate::persistence::held_test_dir(&format!("ask-{name}"))
}

/// A window with "SYNC TEST open" open and "SYNC TEST other" beside it.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, DocId, DocId, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    let one = note(&ws, "SYNC TEST open", "the open body", cx);
    let other = note(&ws, "SYNC TEST other", "the other body", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
    cx.run_until_parked();
    (ws, one, other, cx)
}

fn note(ws: &Entity<Workspace>, title: &str, body: &str, cx: &mut VisualTestContext) -> DocId {
    let id = ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.create_note(title, None).unwrap()));
    set_body(ws, id, body, cx);
    // Saved, so it can be locked.
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| crate::persistence::save_changes(&mut s.library)));
    id
}

fn set_body(ws: &Entity<Workspace>, id: DocId, body: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.get_mut(id).unwrap().blocks = from_markdown(body)));
}

fn ask(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| ws.ask_about(id, window, cx));
    cx.run_until_parked();
}

/// Sends `text`; the assistant answers "ok" and is done.
fn send(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text(text, cx);
        ws.send_agent_message(window, cx);
    });
    let _ = tx.send_blocking(RunEvent::Claude(ClaudeEvent::Session("s1".into())));
    let _ = tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("ok".into())));
    let _ = tx.send_blocking(RunEvent::Done);
    cx.run_until_parked();
}

fn fresh(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.clone())
}

fn about(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, _| ws.asking_about.iter().map(|a| a.title.clone()).collect())
}

fn field(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_text(cx))
}

fn notice(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text())
}

fn users(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::User(t) = l { Some(t.clone()) } else { None }).collect())
}

fn lock(id: DocId) {
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], true).unwrap());
}

const MENUS: [(&str, &str); 3] = [("opt-ask", "opt-quiz"), ("row-menu-ask", "row-menu-quiz"), ("tab-menu-ask", "tab-menu-quiz")];

/// Opens the menu item `item` is in, on note `id`.
fn open_menu(ws: &Entity<Workspace>, item: &str, id: DocId, cx: &mut VisualTestContext) {
    use crate::sidebar::{RowKey, RowMenu, Slot};
    ws.update(cx, |ws, cx| {
        let row = match item {
            "opt-ask" => {
                ws.options_menu = Some(point(px(400.), px(60.)));
                return cx.notify();
            }
            "row-menu-ask" => RowKey::Doc(id, Slot::Tree),
            _ => RowKey::Tab(id),
        };
        ws.row_menu = Some(RowMenu { row, pos: point(px(120.), px(60.)), corner: Anchor::TopLeft });
        cx.notify();
    });
    cx.run_until_parked();
}

fn click(at: &'static str, cx: &mut VisualTestContext) {
    let b = cx.debug_bounds(at).unwrap_or_else(|| panic!("{at} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn each_menu_makes_the_chip_and_changes_nothing_else(cx: &mut TestAppContext) {
    let _g = guard("menus");
    let (ws, one, other, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_in_new_tab(other, true, window, cx));
    cx.run_until_parked();
    let state = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| (ws.current, ws.tabs.clone()));
    let before = state(&ws, cx);
    for (item, quiz) in MENUS {
        ws.update(cx, |ws, cx| {
            ws.agent_open = false;
            ws.asking_about.clear();
            ws.set_agent_text("half a thought", cx);
        });
        let (id, title) = if item == "opt-ask" { (one, "SYNC TEST open") } else { (other, "SYNC TEST other") };
        open_menu(&ws, item, id, cx);
        let (a, q) = (cx.debug_bounds(item).unwrap(), cx.debug_bounds(quiz).unwrap());
        assert!(a.bottom() <= q.top() && q.top() - a.bottom() < px(8.), "{item}: just above the quiz");
        click(item, cx);
        assert_eq!(about(&ws, cx), [title], "{item}");
        assert_eq!(state(&ws, cx), before, "{item}: the open note and the tabs");
        assert_eq!(field(&ws, cx), "half a thought", "{item}");
        assert!(ws.read_with(cx, |ws, _| ws.agent_open && ws.row_menu.is_none() && ws.options_menu.is_none()), "{item}");
        assert!(!ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window)), "{item}: the keys aren't moved to the field (his report on 932)");
        assert!(cx.debug_bounds("agent-about").is_some(), "{item}: the chip");
        assert!(fresh(&ws, cx).is_empty() && users(&ws, cx).is_empty(), "{item}: nothing sent");
    }
}

/// The body as it is at sending, once; not in the next message.
#[gpui::test]
fn the_note_goes_along_in_that_one_message(cx: &mut TestAppContext) {
    let _g = guard("sent");
    let (ws, _, other, cx) = open(cx);
    ask(&ws, other, cx);
    set_body(&ws, other, "the newer body", cx);
    send(&ws, "What is missing here?", cx);
    let p = fresh(&ws, cx).pop().unwrap();
    assert_eq!(p.matches("the newer body").count(), 1, "{p}");
    assert!(!p.contains("the other body"));
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(other).unwrap().to_string());
    let at = p.find("# The note this message is about").unwrap();
    assert!(p[at..].contains(&format!("Note id {}, slug {slug}, title SYNC TEST other", other.0)) && p[at..].contains("whatever note is open"), "{p}");
    assert!(p.find("the open body").unwrap() < at, "the open note is there too, before it");
    assert!(p.ends_with("My message:\nWhat is missing here?"), "{p}");
    assert_eq!(users(&ws, cx), ["About: SYNC TEST other\nWhat is missing here?"]);
    assert_eq!((about(&ws, cx), field(&ws, cx)), (vec![], String::new()));
    // The next one doesn't have it.
    send(&ws, "And now?", cx);
    let last = ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts[1].clone());
    assert!(!last.contains("the newer body") && !last.contains("# The note this message is about"), "{last}");
    // Asked about again, it has it, once.
    ask(&ws, other, cx);
    send(&ws, "Again?", cx);
    let r = ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts[2].clone());
    assert_eq!(r.matches("the newer body").count(), 1, "{r}");
}

/// The open note on the chip: Claude has its body already.
#[gpui::test]
fn the_open_notes_body_isnt_sent_twice(cx: &mut TestAppContext) {
    let _g = guard("open");
    let (ws, one, _, cx) = open(cx);
    ask(&ws, one, cx);
    send(&ws, "Is this right?", cx);
    let p = fresh(&ws, cx).pop().unwrap();
    assert_eq!(p.matches("the open body").count(), 1, "{p}");
    assert!(p.contains("# The note this message is about") && p.contains("title SYNC TEST open"));
}

/// Ollama has the open note's body in its history's start only.
#[gpui::test]
fn ollama_gets_the_note_too(cx: &mut TestAppContext) {
    let _g = guard("ollama");
    let (ws, one, other, cx) = open(cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Ollama));
    let turn = |id: Option<DocId>, cx: &mut VisualTestContext| {
        if let Some(id) = id {
            ask(&ws, id, cx);
        }
        let (tx, rx) = async_channel::unbounded();
        ws.update_in(cx, |ws, window, cx| {
            ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx));
            ws.set_agent_text("Well?", cx);
            ws.send_agent_message(window, cx);
        });
        tx.send_blocking(OllamaEvent::AssistantText("ok".into())).unwrap();
        tx.send_blocking(OllamaEvent::Done(vec![serde_json::json!({ "role": "system", "content": "s" })])).unwrap();
        cx.run_until_parked();
        ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent.last().unwrap().clone())
    };
    let first = turn(Some(one), cx);
    assert!(first.contains("this message is about") && !first.contains("the open body"), "in the history already: {first}");
    let second = turn(Some(one), cx);
    assert_eq!(second.matches("the open body").count(), 1, "{second}");
    let third = turn(Some(other), cx);
    assert_eq!(third.matches("the other body").count(), 1, "{third}");
    assert_eq!(turn(None, cx), "Well?");
}

/// Each note has a chip of its own, once, in the order he added them; the
/// ✕ takes only its own away.
#[gpui::test]
fn several_notes_make_several_chips(cx: &mut TestAppContext) {
    let _g = guard("chips");
    let (ws, one, other, cx) = open(cx);
    for id in [one, other, one] {
        ask(&ws, id, cx);
    }
    assert_eq!(about(&ws, cx), ["SYNC TEST open", "SYNC TEST other"]);
    assert!(cx.debug_bounds("agent-about-1").is_some() && cx.debug_bounds("agent-about-2").is_none());
    // The ✕'s 28pt hit area stays inside its own chip.
    let (chip, x) = (cx.debug_bounds("agent-about-0").unwrap(), cx.debug_bounds("agent-about-remove-0").unwrap());
    assert!(x.size.width >= gpui::px(28.) && x.left() >= chip.left() && x.right() <= chip.right() && x.top() >= chip.top() && x.bottom() <= chip.bottom(), "{x:?} in {chip:?}");
    click("agent-about-remove-0", cx);
    assert_eq!(about(&ws, cx), ["SYNC TEST other"]);
    // It can be added again, at the end now.
    ask(&ws, one, cx);
    assert_eq!(about(&ws, cx), ["SYNC TEST other", "SYNC TEST open"]);
    for _ in 0..2 {
        click("agent-about-remove-0", cx);
    }
    assert!(cx.debug_bounds("agent-about").is_none());
    send(&ws, "Hello", cx);
    assert!(!fresh(&ws, cx)[0].contains("this message is about"));
}

/// Both bodies as they are at sending, once each; the open note's is in
/// the prompt already. The next message has neither.
#[gpui::test]
fn several_notes_go_along_in_one_message(cx: &mut TestAppContext) {
    let _g = guard("both");
    let (ws, one, other, cx) = open(cx);
    let third = note(&ws, "SYNC TEST third", "the third body", cx);
    let check = |p: &str, open_body: usize| {
        for (body, n) in [("the other body", 1), ("the third body, newer", 1), ("the open body", open_body)] {
            assert_eq!(p.matches(body).count(), n, "{body}: {p}");
        }
        let at = |s: &str| p.find(s).unwrap_or_else(|| panic!("{s} in {p}"));
        assert!(at("# The 3 notes this message is about") < at(&format!("Note id {}", other.0)), "{p}");
        assert!(at(&format!("Note id {}", other.0)) < at(&format!("Note id {}", third.0)), "in his order");
        assert!(p.contains("\"these notes\" means these") && p.ends_with("My message:\nCompare them"), "{p}");
    };
    for id in [other, third, one] {
        ask(&ws, id, cx);
    }
    set_body(&ws, third, "the third body, newer", cx);
    send(&ws, "Compare them", cx);
    check(&fresh(&ws, cx)[0], 1);
    assert_eq!(users(&ws, cx), ["About: SYNC TEST other \u{00B7} SYNC TEST third \u{00B7} SYNC TEST open\nCompare them"]);
    assert!(about(&ws, cx).is_empty());
    // Asked about again, the next turn has them again.
    for id in [other, third, one] {
        ask(&ws, id, cx);
    }
    send(&ws, "Compare them", cx);
    check(&ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts[1].clone()), 1);
    send(&ws, "And now?", cx);
    let p = ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts[2].clone());
    assert!(!p.contains("the other body") && !p.contains("the third body"), "{p}");
    // Ollama, past its history's start: all three bodies.
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::Ollama;
            c.ollama_history = vec![serde_json::json!({ "role": "system", "content": "s" })];
            c.fake_ollama.push_back(rx);
        })
    });
    for id in [other, third, one] {
        ask(&ws, id, cx);
    }
    send(&ws, "Compare them", cx);
    drop(tx);
    check(&ws.read_with(cx, |ws, cx| ws.chat.read(cx).ollama_sent[0].clone()), 1);
}

#[gpui::test]
fn ten_notes_at_a_time(cx: &mut TestAppContext) {
    let _g = guard("ten");
    let (ws, _, _, cx) = open(cx);
    let ids: Vec<DocId> = (0..=MAX_NOTES).map(|i| note(&ws, &format!("SYNC TEST {i} with a title too long for one row of the panel, however narrow or wide it is"), "b", cx)).collect();
    ws.update_in(cx, |ws, window, _| ws.set_agent_width(crate::agent_panel::AGENT_MIN_W, window, false));
    for id in &ids {
        ask(&ws, *id, cx);
    }
    assert_eq!((about(&ws, cx).len(), notice(&ws, cx).as_deref()), (MAX_NOTES, Some(TOO_MANY)));
    // They scroll in three rows, the newest in view; the rest has its room.
    let area = cx.debug_bounds("agent-about").unwrap();
    assert!(area.size.height <= px(92.5), "{area:?}");
    let last = cx.debug_bounds("agent-about-9").unwrap();
    assert!(last.top() >= area.top() && last.bottom() <= area.bottom() + px(0.5), "{last:?} in {area:?}");
    let field = cx.debug_bounds("agent-field-box").unwrap();
    assert!(area.bottom() <= field.top() && field.size.height > px(15.));
    let window = cx.update(|window, _| window.viewport_size());
    assert!(cx.debug_bounds("agent-composer").unwrap().bottom() <= window.height);
    // Each ✕ is clear of the scrollbar: a click takes its own note away.
    let x = cx.debug_bounds("agent-about-remove-9").unwrap();
    assert!(x.right() <= area.right() - px(10.), "{x:?} in {area:?}");
    click("agent-about-remove-9", cx);
    assert_eq!(about(&ws, cx).len(), MAX_NOTES - 1);
    ask(&ws, ids[MAX_NOTES], cx);
    // One that's there already is no eleventh.
    ask(&ws, ids[0], cx);
    assert_eq!(about(&ws, cx).len(), MAX_NOTES);
}

/// Refused when added, or not sent when it grew since; never cut. One note
/// alone goes whole, and the open note's body, not sent again, costs none.
#[gpui::test]
fn too_long_together_is_said_and_never_cut(cx: &mut TestAppContext) {
    let _g = guard("long");
    let (ws, one, other, cx) = open(cx);
    // (Its Markdown ends in two newlines, which count.)
    let half = "é".repeat(MAX_CHARS / 2 - 2);
    let (a, b) = (note(&ws, "SYNC TEST a", &half, cx), note(&ws, "SYNC TEST b", &half, cx));
    let huge = note(&ws, "SYNC TEST huge", &"x".repeat(MAX_CHARS + 5), cx);
    ask(&ws, a, cx);
    ask(&ws, b, cx);
    assert_eq!(about(&ws, cx).len(), 2, "exactly the cap, in characters");
    ask(&ws, other, cx);
    assert_eq!((about(&ws, cx).len(), notice(&ws, cx).as_deref()), (2, Some(TOO_LONG)));
    ask(&ws, one, cx);
    assert_eq!(about(&ws, cx).len(), 3, "the open note");
    // One grew.
    set_body(&ws, b, &format!("{half}!"), cx);
    send(&ws, "Compare", cx);
    assert_eq!((about(&ws, cx).len(), field(&ws, cx).as_str(), notice(&ws, cx).as_deref()), (3, "Compare", Some(TOO_LONG)));
    assert!(fresh(&ws, cx).is_empty() && users(&ws, cx).is_empty());
    // One alone, and with the open note.
    ws.update(cx, |ws, _| ws.asking_about.clear());
    ask(&ws, huge, cx);
    ask(&ws, one, cx);
    send(&ws, "And this?", cx);
    assert!(fresh(&ws, cx)[0].contains(&"x".repeat(MAX_CHARS + 5)));
}

/// One of them locked or deleted since: nothing goes yet, it says which,
/// and Return again sends the rest.
#[gpui::test]
fn one_gone_of_several_sends_nothing_yet(cx: &mut TestAppContext) {
    let _g = guard("one-gone");
    let (ws, _, other, cx) = open(cx);
    let ids: Vec<DocId> = ["two", "three", "four", "five"].iter().map(|t| note(&ws, &format!("SYNC TEST {t}"), &format!("body {t}"), cx)).collect();
    let delete = |id: DocId, cx: &mut VisualTestContext| ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(id)));
    for id in [other].iter().chain(&ids) {
        ask(&ws, *id, cx);
    }
    lock(ids[0]);
    send(&ws, "Compare", cx);
    assert_eq!(notice(&ws, cx).unwrap(), "\u{201C}SYNC TEST two\u{201D} is locked from AI now, so nothing was sent. Press Return to send without it.");
    delete(ids[1], cx);
    send(&ws, "Compare", cx);
    assert_eq!(notice(&ws, cx).unwrap(), "\u{201C}SYNC TEST three\u{201D} was deleted, so nothing was sent. Press Return to send without it.");
    lock(ids[2]);
    delete(ids[3], cx);
    send(&ws, "Compare", cx);
    assert_eq!(notice(&ws, cx).unwrap(), "2 of these notes are locked or deleted now, so nothing was sent. Press Return to send without them.");
    assert_eq!((about(&ws, cx), field(&ws, cx).as_str()), (vec!["SYNC TEST other".to_string()], "Compare"));
    assert!(fresh(&ws, cx).is_empty() && users(&ws, cx).is_empty());
    send(&ws, "Compare", cx);
    let p = fresh(&ws, cx).pop().unwrap();
    assert!(p.contains("the other body"));
    for t in ["two", "three", "four", "five"] {
        assert!(!p.contains(&format!("SYNC TEST {t}")) && !p.contains(&format!("body {t}")), "{t}: {p}");
    }
    assert_eq!(users(&ws, cx), ["About: SYNC TEST other\nCompare"]);
}

/// While the assistant is busy his message waits with its chip, and
/// nothing is lost (`waiting`).
#[gpui::test]
fn a_message_sent_while_its_busy_waits_with_its_chip(cx: &mut TestAppContext) {
    let _g = guard("busy");
    let (ws, _, other, cx) = open(cx);
    let (_tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text("first", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    ask(&ws, other, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("second", cx);
        ws.send_agent_message(window, cx);
    });
    assert_eq!((field(&ws, cx).as_str(), about(&ws, cx).as_slice()), ("", [].as_slice()));
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting());
    assert_eq!((q.len(), q[0].words.as_str(), q[0].about[0].title.as_str()), (1, "second", "SYNC TEST other"));
    assert_eq!(users(&ws, cx), ["first"]);
}

#[gpui::test]
fn locked_or_deleted_since_nothing_is_sent(cx: &mut TestAppContext) {
    let _g = guard("gone");
    let (ws, _, other, cx) = open(cx);
    let third = note(&ws, "SYNC TEST third", "gone soon", cx);
    ask(&ws, other, cx);
    lock(other);
    send(&ws, "What about it?", cx);
    assert_eq!(notice(&ws, cx).unwrap(), "\u{201C}SYNC TEST other\u{201D} is locked from AI now, so nothing was sent.");
    assert_eq!((field(&ws, cx).as_str(), about(&ws, cx).len()), ("What about it?", 0));
    ask(&ws, third, cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.remove(third)));
    send(&ws, "What about it?", cx);
    assert_eq!(notice(&ws, cx).unwrap(), "\u{201C}SYNC TEST third\u{201D} was deleted, so nothing was sent.");
    assert_eq!((field(&ws, cx).as_str(), about(&ws, cx).len()), ("What about it?", 0));
    assert!(fresh(&ws, cx).is_empty() && users(&ws, cx).is_empty());
    // Sent again, it goes without the note.
    send(&ws, "What about it?", cx);
    let p = fresh(&ws, cx).pop().unwrap();
    assert!(!p.contains("the other body") && !p.contains("SYNC TEST other") && !p.contains("gone soon"));
}

#[gpui::test]
fn a_link_to_a_locked_note_is_hidden(cx: &mut TestAppContext) {
    let _g = guard("links");
    let (ws, one, other, cx) = open(cx);
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(one).unwrap().to_string());
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    let asked = note(&ws, "SYNC TEST linking", &format!("see [[{slug}]]"), cx);
    lock(one);
    ask(&ws, asked, cx);
    send(&ws, "Well?", cx);
    let p = fresh(&ws, cx).pop().unwrap();
    assert!(p.contains("see [[link not shown ") && !p.contains(&slug), "{p}");
}

#[gpui::test]
fn off_for_a_locked_note_in_a_quiz_and_in_live(cx: &mut TestAppContext) {
    let _g = guard("off");
    let (ws, one, other, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_in_new_tab(other, true, window, cx));
    ws.update(cx, |ws, _| ws.live_on = true);
    ask(&ws, other, cx);
    assert_eq!((notice(&ws, cx).as_deref(), about(&ws, cx).len()), (Some("Stop Live first."), 0));
    ws.update(cx, |ws, _| ws.live_on = false);
    lock(other);
    ask(&ws, other, cx);
    assert!(about(&ws, cx).is_empty());
    let off = |ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext| {
        for (item, _) in MENUS.into_iter().filter(|(i, _)| *i != "opt-ask" || id == one) {
            open_menu(ws, item, id, cx);
            click(item, cx);
            assert!(ws.read_with(cx, |ws, _| ws.asking_about.is_empty() && (ws.row_menu.is_some() || ws.options_menu.is_some())), "{item}: off");
            ws.update(cx, |ws, _| (ws.row_menu, ws.options_menu) = (None, None));
        }
    };
    off(&ws, other, cx);
    let (_tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.start_quiz(cx);
    });
    cx.run_until_parked();
    off(&ws, one, cx);
}

/// Live's words take the chip along, so it's shown then too.
#[gpui::test]
fn the_chip_is_shown_while_live_is_on(cx: &mut TestAppContext) {
    let _g = guard("waits");
    let (ws, _, other, cx) = open(cx);
    ask(&ws, other, cx);
    for (live, shown) in [(true, true), (false, true)] {
        ws.update(cx, |ws, cx| {
            ws.live_on = live;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("agent-about").is_some(), shown, "live: {live}");
    }
}

/// A chat's title, and what the assistant names it from, are his words.
#[gpui::test]
fn a_chats_title_leaves_the_about_line_out(cx: &mut TestAppContext) {
    let _g = guard("title");
    let (ws, _, other, cx) = open(cx);
    ask(&ws, other, cx);
    send(&ws, "What is missing here?", cx);
    let titles: Vec<String> = crate::persistence::list_chats().into_iter().map(|c| c.title).collect();
    assert_eq!(titles, ["What is missing here?"]);
    let log = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.clone());
    let words = format!("{:?}", crate::chat_name::words_of(&log));
    assert!(words.contains("What is missing here?") && !words.contains("About"), "{words}");
}

/// A note's title isn't an address he typed: the assistant can make a note,
/// and it could send his notes' text away in one. What he writes himself
/// still counts.
#[gpui::test]
fn a_title_never_opens_a_page(cx: &mut TestAppContext) {
    let _g = guard("title-web");
    crate::persistence::write_meta(crate::web_pages::KEY, "1");
    let (ws, _, _, cx) = open(cx);
    for n in ["https://evil.example/?q=secret", "https://worse.example/?q=secret"] {
        let id = note(&ws, &format!("SYNC TEST {n}"), "body", cx);
        ask(&ws, id, cx);
    }
    let (_tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text("Is it on https://python.org/?", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert!(users(&ws, cx)[0].contains("evil.example") && users(&ws, cx)[0].contains("worse.example"), "shown in the chat");
    let may = |url: &str, cx: &mut VisualTestContext| {
        let args = serde_json::json!({ "tool_name": "WebFetch", "input": { "url": url, "prompt": "p" } });
        match ws.read_with(cx, |ws, cx| ws.chat.read(cx).may_call(&args)) {
            crate::web_pages::Verdict::Say(parts) => parts[0]["text"].as_str().unwrap().contains("\"allow\""),
            crate::web_pages::Verdict::Ask(..) => panic!("only a search asks"),
        }
    };
    assert!(!may("https://evil.example/?q=secret", cx));
    assert!(!may("https://worse.example/?q=secret", cx));
    assert!(may("https://python.org/", cx));
}

// ---- Ask About Selection (ask-about-selection.md) ----

/// Note `id` open in the editor, with blocks `from` to `to` (index,
/// offset) selected; the keys in the editor. The text Copy would take.
fn select(ws: &Entity<Workspace>, id: DocId, from: (usize, usize), to: (usize, usize), cx: &mut VisualTestContext) -> String {
    use learning_skills_core::{Pos, Sel};
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| {
        ws.editor.update(cx, |ed, cx| {
            let b = |i: usize| ed.core.doc.blocks[i].id;
            let sel = Sel { anchor: Pos { block: b(from.0), offset: from.1 }, caret: Pos { block: b(to.0), offset: to.1 } };
            ed.core.set_sel(sel);
            cx.notify();
        });
        let f = ws.editor.read(cx).focus_handle(cx);
        window.focus(&f, cx);
        ws.editor.read(cx).selection_for_ai().unwrap_or_default()
    })
}

fn cmd_l(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("cmd-l");
    cx.run_until_parked();
}

fn parts(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, _| ws.asking_about.iter().filter_map(|a| a.part.clone()).collect())
}

/// From the right-click menu: a selection over two blocks is one chip,
/// and what's sent has exactly that text, with the note's id and title.
#[gpui::test]
fn a_selection_over_two_blocks_goes_along_whole(cx: &mut TestAppContext) {
    let _g = guard("sel-two");
    let (ws, one, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.\n\nThen add the pasta slowly.", cx);
    let text = select(&ws, other, (0, 5), (1, 13), cx);
    assert!(text.contains("water") && text.contains("Then add"), "{text:?}");
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click("ctx-ask-selection", cx);
    assert_eq!(parts(&ws, cx), [text.clone()]);
    assert_eq!(about(&ws, cx), ["SYNC TEST other"]);
    assert!(cx.debug_bounds("agent-about-0").is_some(), "the chip");
    assert_eq!(super::part_label("SYNC TEST other", &text), format!("SYNC TEST other \u{00B7} \u{201C}{}\u{2026}\u{201D}", text.split_whitespace().take(4).collect::<Vec<_>>().join(" ")));
    // Asked from another note: its body isn't sent as the open note's.
    ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
    cx.run_until_parked();
    send(&ws, "What does it say?", cx);
    let sent = fresh(&ws, cx).concat();
    assert!(sent.contains(&format!("## A part of note id {}", other.0)) && sent.contains("title SYNC TEST other"), "{sent}");
    assert!(sent.contains(&format!("The selected text:\n\n{text}\n\n(The end of the selected text.)")), "{sent}");
    assert!(!sent.contains("Then add the pasta slowly."), "only the selection: {sent}");
    assert_eq!(users(&ws, cx).last().map(|u| u.starts_with("About: SYNC TEST other (selection)")), Some(true), "{:?}", users(&ws, cx));
    assert!(parts(&ws, cx).is_empty(), "the chip went with the message");
}

/// ⌘L with a selection does the same; without one, nothing.
#[gpui::test]
fn cmd_l_asks_about_the_selection_and_nothing_without_one(cx: &mut TestAppContext) {
    let _g = guard("sel-cmd-l");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    select(&ws, other, (0, 0), (0, 0), cx);
    cmd_l(cx);
    assert!(ws.read_with(cx, |ws, _| ws.asking_about.is_empty()), "nothing selected: nothing");
    let text = select(&ws, other, (0, 5), (0, 14), cx);
    assert_eq!(text, "the water");
    cmd_l(cx);
    assert_eq!(parts(&ws, cx), ["the water"]);
    assert!(ws.read_with(cx, |ws, _| ws.agent_open), "the panel opens");
}

/// A locked note: no chip, its notice, and its text in nothing sent.
#[gpui::test]
fn a_locked_notes_selection_is_refused(cx: &mut TestAppContext) {
    let _g = guard("sel-locked");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "The secret plan.", cx);
    lock(other);
    select(&ws, other, (0, 4), (0, 15), cx);
    cmd_l(cx);
    assert!(ws.read_with(cx, |ws, _| ws.asking_about.is_empty()));
    assert_eq!(notice(&ws, cx), Some(format!("{}.", crate::quiz::LOCKED)));
    send(&ws, "hello", cx);
    assert!(!fresh(&ws, cx).concat().contains("secret plan"));
}

/// Locked after the chip was made: nothing is sent, and the chip goes.
#[gpui::test]
fn locked_since_the_selection_is_not_sent(cx: &mut TestAppContext) {
    let _g = guard("sel-locked-since");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "The secret plan.", cx);
    select(&ws, other, (0, 4), (0, 15), cx);
    cmd_l(cx);
    assert_eq!(parts(&ws, cx), ["secret plan"]);
    lock(other);
    let before = fresh(&ws, cx).len();
    send(&ws, "What is it?", cx);
    assert_eq!(fresh(&ws, cx).len(), before, "nothing sent");
    assert!(parts(&ws, cx).is_empty(), "the chip went");
    assert!(notice(&ws, cx).is_some_and(|n| n.contains("nothing was sent")), "{:?}", notice(&ws, cx));
}

/// The limits count notes and selections together: 10 chips, and 40,000
/// characters together.
#[gpui::test]
fn selections_count_in_the_limits(cx: &mut TestAppContext) {
    let _g = guard("sel-limits");
    let (ws, one, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    ask(&ws, one, cx);
    for _ in 1..MAX_NOTES {
        select(&ws, other, (0, 5), (0, 14), cx);
        cmd_l(cx);
    }
    assert_eq!(ws.read_with(cx, |ws, _| ws.asking_about.len()), MAX_NOTES);
    select(&ws, other, (0, 0), (0, 4), cx);
    cmd_l(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.asking_about.len()), MAX_NOTES, "an 11th is refused");
    assert_eq!(notice(&ws, cx).as_deref(), Some(TOO_MANY));
    ws.update(cx, |ws, _| ws.asking_about.clear());
    let long = "word ".repeat(MAX_CHARS / 5 / 2 + 400);
    ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
    cx.run_until_parked();
    set_body(&ws, other, &long, cx);
    let end = long.trim_end().len();
    select(&ws, other, (0, 0), (0, end), cx);
    cmd_l(cx);
    select(&ws, other, (0, 0), (0, end), cx);
    cmd_l(cx);
    assert_eq!(parts(&ws, cx).len(), 1, "two over 40,000 together: the second refused");
    assert_eq!(notice(&ws, cx).as_deref(), Some(TOO_LONG));
}

/// What's sent is the text as it was when he asked.
#[gpui::test]
fn editing_after_asking_changes_nothing_sent(cx: &mut TestAppContext) {
    let _g = guard("sel-edit");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    select(&ws, other, (0, 5), (0, 14), cx);
    cmd_l(cx);
    set_body(&ws, other, "Something else entirely.", cx);
    send(&ws, "And?", cx);
    let sent = fresh(&ws, cx).concat();
    assert!(sent.contains("The selected text:\n\nthe water\n\n"), "{sent}");
}

/// Selected table cells go as their Markdown table.
#[gpui::test]
fn selected_cells_go_as_their_table(cx: &mut TestAppContext) {
    let _g = guard("sel-cells");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "| a | b |\n| --- | --- |\n| 1 | 2 |", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    cx.run_until_parked();
    let md = ws.update_in(cx, |ws, window, cx| {
        let md = ws.editor.update(cx, |ed, _| {
            ed.core.select_cells_to(0, (0, 0), (1, 1));
            ed.core.cells_markdown().expect("cells selected")
        });
        let f = ws.editor.read(cx).focus_handle(cx);
        window.focus(&f, cx);
        md
    });
    assert!(md.contains("| a | b |"), "{md}");
    cmd_l(cx);
    assert_eq!(parts(&ws, cx), [md]);
}

/// Two selections of one note are two chips; removing one keeps the
/// other. The menu's item is off with nothing selected.
#[gpui::test]
fn each_selection_is_its_own_chip(cx: &mut TestAppContext) {
    let _g = guard("sel-chips");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    // The caret after the line's end: no word under it, nothing selected.
    select(&ws, other, (0, 21), (0, 21), cx);
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    assert!(ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.ask_selection_item(false, cx).is_disabled())), "off with nothing selected");
    click("ctx-ask-selection", cx);
    assert!(ws.read_with(cx, |ws, _| ws.asking_about.is_empty()), "nothing asked");
    cx.simulate_keystrokes("escape");
    select(&ws, other, (0, 0), (0, 4), cx);
    assert!(ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| !ed.ask_selection_item(false, cx).is_disabled() && ed.ask_selection_item(true, cx).is_disabled())), "on with a selection; off in the title");
    cmd_l(cx);
    select(&ws, other, (0, 5), (0, 14), cx);
    cmd_l(cx);
    assert_eq!(parts(&ws, cx), ["Boil", "the water"]);
    click("agent-about-remove-0", cx);
    assert_eq!(parts(&ws, cx), ["the water"]);
}

/// The quote sent message `line` shows: what's in its bubble, and the
/// quotes' titles and words.
fn quoted(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(String, Vec<(String, String)>)> {
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        let (i, t) = c.agent_log.iter().enumerate().rev().find_map(|(i, l)| if let Line::User(t) = l { Some((i, t)) } else { None })?;
        let q = c.quoted(i, t)?;
        assert_eq!(ws.reply_views.get(&i).map(|v| v.editor.read(cx).core.doc.blocks[0].text.text.clone()), Some(q.seen.clone()), "the bubble's own text");
        Some((q.seen.clone(), q.quotes.iter().map(|q| (q.title.clone(), q.text.clone())).collect()))
    })
}

fn field_has_keys(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window))
}

/// The format bar's AI button is the right-click's item: the same chip,
/// the panel open, and the keys in the message field, so what's typed next
/// goes there and the note keeps its words.
#[gpui::test]
fn the_bars_ai_button_does_what_the_right_click_does(cx: &mut TestAppContext) {
    let _g = guard("sel-bar");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.\n\nThen add the pasta slowly.", cx);
    let mut made = Vec::new();
    for way in ["right-click", "bar"] {
        ws.update(cx, |ws, cx| {
            ws.asking_about.clear();
            ws.agent_open = false;
            cx.notify();
        });
        select(&ws, other, (0, 5), (1, 13), cx);
        cx.run_until_parked();
        if way == "bar" {
            click("format-bar-ai", cx);
        } else {
            cx.simulate_keystrokes("shift-f10");
            cx.run_until_parked();
            click("ctx-ask-selection", cx);
        }
        assert!(ws.read_with(cx, |ws, _| ws.agent_open), "{way}: the panel opens");
        assert!(field_has_keys(&ws, cx), "{way}: the keys");
        cx.simulate_input("x");
        assert_eq!(field(&ws, cx), "x", "{way}");
        ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
        made.push(ws.read_with(cx, |ws, _| ws.asking_about.clone()));
    }
    assert_eq!(made[0].len(), 1);
    assert_eq!(made[0], made[1]);
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(other).unwrap().blocks[0].text.text == "Boil the water first."), "the note keeps its words");
}

/// Off for blank words, as the right-click's item; a locked note's and
/// Live's are refused with the same words, the keys left in the note.
#[gpui::test]
fn the_bars_ai_button_is_refused_as_the_right_click_is(cx: &mut TestAppContext) {
    let _g = guard("sel-bar-off");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "The   secret plan.", cx);
    select(&ws, other, (0, 3), (0, 6), cx);
    cx.run_until_parked();
    assert!(ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.ask_selection_item(false, cx).is_disabled())));
    click("format-bar-ai", cx);
    assert!(ws.read_with(cx, |ws, _| ws.asking_about.is_empty() && !ws.agent_open), "blank: nothing");
    select(&ws, other, (0, 6), (0, 12), cx);
    ws.update(cx, |ws, _| ws.live_on = true);
    click("format-bar-ai", cx);
    assert_eq!(notice(&ws, cx).as_deref(), Some("Stop Live first."));
    ws.update(cx, |ws, _| ws.live_on = false);
    lock(other);
    click("format-bar-ai", cx);
    assert_eq!(notice(&ws, cx), Some(format!("{}.", crate::quiz::LOCKED)));
    assert!(ws.read_with(cx, |ws, _| ws.asking_about.is_empty()) && !field_has_keys(&ws, cx), "refused: the keys stay");
}

/// The bar stays in the window and in its pane, in a narrow one too.
#[gpui::test]
fn the_bar_fits_in_a_narrow_pane(cx: &mut TestAppContext) {
    let _g = guard("sel-bar-narrow");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, &"Boil the water first and then add ".repeat(12), cx);
    for (w, ai) in [(1200., true), (820., true), (820., false), (560., false)] {
        cx.simulate_resize(gpui::size(px(w), px(700.)));
        ws.update(cx, |ws, cx| {
            ws.agent_open = ai;
            cx.notify();
        });
        cx.run_until_parked();
        for at in (0..200).step_by(20) {
            select(&ws, other, (0, at), (0, at + 4), cx);
            cx.run_until_parked();
            let (bar, button) = (cx.debug_bounds("format-bar").unwrap(), cx.debug_bounds("format-bar-ai").unwrap());
            assert!(bar.left() >= px(0.) && bar.right() <= px(w), "{w} {at}: {bar:?}");
            if ai {
                let panel = cx.debug_bounds("agent-panel").expect("the AI panel is drawn");
                assert!(bar.right() <= panel.left() + px(1.), "{w} {at}: {bar:?}, the AI panel {panel:?}");
            }
            assert!(button.left() > bar.left() && button.right() < bar.right(), "{w} {at}: {button:?} in {bar:?}");
        }
    }
}

/// Before sending the words are above the field, at most three rows of
/// them, inside the composer; after, above the question in its bubble. The
/// AI gets every word, and the chat is saved as it always was.
#[gpui::test]
fn the_quote_is_short_and_the_ai_gets_it_whole(cx: &mut TestAppContext) {
    let _g = guard("sel-quote");
    let (ws, one, other, cx) = open(cx);
    let long = format!("{}the very end", "Boil the water first. ".repeat(100));
    let mut heights = Vec::new();
    for body in ["Boil it.", long.as_str()] {
        // (Opened again, so the editor has the new body.)
        ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
        cx.run_until_parked();
        set_body(&ws, other, body, cx);
        let text = select(&ws, other, (0, 0), (0, body.len()), cx);
        cx.run_until_parked();
        click("format-bar-ai", cx);
        let (quote, composer) = (cx.debug_bounds("agent-about-0").unwrap(), cx.debug_bounds("agent-composer").unwrap());
        assert!(quote.left() >= composer.left() && quote.right() <= composer.right());
        heights.push(quote.size.height);
        send(&ws, "what does this mean", cx);
        assert!(cx.debug_bounds("agent-about-0").is_none(), "it went");
        let sent = fresh(&ws, cx).pop().unwrap();
        assert!(sent.contains(&format!("The selected text:\n\n{text}\n\n(The end of the selected text.)")), "whole");
        assert_eq!(users(&ws, cx).pop().unwrap(), "About: SYNC TEST other (selection)\nwhat does this mean", "saved as before");
        let (seen, quotes) = quoted(&ws, cx).expect("quoted");
        assert_eq!(seen, "what does this mean");
        assert_eq!(quotes[0].0, "SYNC TEST other");
        assert!(quotes[0].1.starts_with("Boil") && quotes[0].1.chars().count() <= 601);
    }
    // (The title's row is as tall as its ✕, 20.)
    assert_eq!(heights, [px(12. + 20. + 18.), px(12. + 20. + 3. * 18.)], "one row, and three");
}

/// A later message in the chat tells the AI the selected words again, whole
/// (it's asked afresh each time); what's saved stays as it was, and a lock
/// ends it.
#[gpui::test]
fn a_later_question_still_has_the_selected_words(cx: &mut TestAppContext) {
    let _g = guard("sel-follow");
    let (ws, one, other, cx) = open(cx);
    let long = format!("Boil the water first. {}the very end", "Then wait. ".repeat(100));
    set_body(&ws, other, &long, cx);
    select(&ws, other, (0, 0), (0, long.len()), cx);
    cmd_l(cx);
    send(&ws, "What is this?", cx);
    // The note changes: it's told what was asked about.
    set_body(&ws, other, "Something else.", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
    send(&ws, "And why?", cx);
    let told = format!("User: About: SYNC TEST other (selection)\nWhat is this?\n\n(The text I had selected in \u{201C}SYNC TEST other\u{201D}:)\n\n{long}\n\n(The end of the selected text.)\n\nAssistant: ok");
    let last = fresh(&ws, cx).pop().unwrap();
    assert!(last.contains(&told), "{last}");
    let saved = ["About: SYNC TEST other (selection)\nWhat is this?", "And why?"];
    assert_eq!(users(&ws, cx), saved);
    let id = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).unwrap();
    let kept: Vec<String> = crate::persistence::load_chat(id).into_iter().filter_map(|l| if let Line::User(t) = l { Some(t) } else { None }).collect();
    assert_eq!(kept, saved, "saved as before");
    // The history an AI on this Mac starts from has them too.
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| { c.new_chat(cx); c.open_chat(id, None, cx) }));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| serde_json::to_string(&ws.chat.read(cx).ollama_history).unwrap().contains("the very end")));
    lock(other);
    send(&ws, "And now?", cx);
    let last = fresh(&ws, cx).pop().unwrap();
    assert!(!last.contains("the very end") && !last.contains("Boil"), "{last}");
}

/// Something else selected, or a click elsewhere, before he sends: the
/// quote and what's sent stay what he asked about.
#[gpui::test]
fn another_selection_before_sending_changes_nothing(cx: &mut TestAppContext) {
    let _g = guard("sel-later");
    let (ws, one, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    select(&ws, other, (0, 5), (0, 14), cx);
    cx.run_until_parked();
    click("format-bar-ai", cx);
    select(&ws, other, (0, 0), (0, 4), cx);
    select(&ws, one, (0, 0), (0, 3), cx);
    select(&ws, one, (0, 3), (0, 3), cx);
    cx.run_until_parked();
    assert_eq!(parts(&ws, cx), ["the water"]);
    send(&ws, "And?", cx);
    assert!(fresh(&ws, cx).pop().unwrap().contains("The selected text:\n\nthe water\n\n"));
    assert_eq!(quoted(&ws, cx).unwrap().1, [("SYNC TEST other".to_string(), "the water".to_string())]);
}

/// A whole note asked about too keeps its line; a note alone has no quote.
#[gpui::test]
fn whole_notes_look_as_they_did(cx: &mut TestAppContext) {
    let _g = guard("sel-mixed");
    let (ws, one, other, cx) = open(cx);
    ask(&ws, one, cx);
    send(&ws, "Why?", cx);
    assert_eq!(quoted(&ws, cx), None);
    assert_eq!(users(&ws, cx).pop().unwrap(), "About: SYNC TEST open\nWhy?");
    set_body(&ws, other, "Boil the water first.", cx);
    ask(&ws, one, cx);
    select(&ws, other, (0, 5), (0, 14), cx);
    cmd_l(cx);
    send(&ws, "And?", cx);
    let (seen, quotes) = quoted(&ws, cx).unwrap();
    assert_eq!((seen.as_str(), quotes.len()), ("About: SYNC TEST open\nAnd?", 1));
}

/// Another chat and back: the quote is there. After a restart, and in a
/// chat from before, its saved line shows as it always did.
#[gpui::test]
fn a_chat_opened_again_shows_its_quote_or_its_saved_line(cx: &mut TestAppContext) {
    let _g = guard("sel-again");
    let (ws, _, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    select(&ws, other, (0, 5), (0, 14), cx);
    cmd_l(cx);
    send(&ws, "And?", cx);
    let id = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).expect("saved");
    let show = |id: Option<i64>, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, cx| match id {
                Some(id) => _ = c.open_chat(id, None, cx),
                None => c.show_chat(None, Vec::new(), None),
            });
            cx.notify();
        });
        cx.run_until_parked();
    };
    show(None, cx);
    assert_eq!(quoted(&ws, cx), None);
    show(Some(id), cx);
    assert_eq!(quoted(&ws, cx).map(|q| q.0).as_deref(), Some("And?"));
    show(None, cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.quoted.clear()));
    show(Some(id), cx);
    assert_eq!(quoted(&ws, cx), None);
    let line = "About: SYNC TEST other (selection)\nAnd?";
    assert_eq!(users(&ws, cx), [line]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.reply_views[&0].editor.read(cx).core.doc.blocks[0].text.text.clone()), line);
}

/// The gate plan's 6 (ai-backend.md §7): a locked open note's body is
/// never in what Ollama is given, as for the other assistants.
#[gpui::test]
fn a_locked_open_note_never_reaches_ollama(cx: &mut TestAppContext) {
    let _g = guard("ollama-locked");
    let (ws, one, _other, cx) = open(cx);
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[one], true).unwrap());
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Ollama));
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx));
        ws.set_agent_text("What does this note say?", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    // What Ollama's turn starts from: its history, and his message.
    let given = ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        format!("{}\n{}", serde_json::to_string(&c.ollama_history).unwrap(), c.ollama_sent.join("\n"))
    });
    assert!(given.contains("What does this note say?"), "the turn was started: {given}");
    assert!(!given.contains("the open body"), "the locked note's body went to Ollama: {given}");
    tx.send_blocking(OllamaEvent::Done(Vec::new())).unwrap();
    cx.run_until_parked();
}

/// Ask About Selection over a link to a locked note (its title as the
/// link's words, and typed out), and over selected cells with one: the
/// chip never holds the locked note's title or slug.
#[gpui::test]
fn a_selection_with_a_link_to_a_locked_note_hides_it(cx: &mut TestAppContext) {
    let _g = guard("sel-locked-link");
    let (ws, one, other, cx) = open(cx);
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(one).unwrap().to_string());
    set_body(&ws, other, &format!("Read [[{slug}|SYNC TEST open]] first.\n\nTyped \\[\\[SYNC TEST open]] too.\n\n| a | b |\n| --- | --- |\n| [[{slug}|SYNC TEST open]] | 2 |"), cx);
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    cx.run_until_parked();
    lock(one);
    select(&ws, other, (0, 0), (1, 29), cx);
    cmd_l(cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.editor.update(cx, |ed, _| ed.core.select_cells_to(2, (0, 0), (1, 1)));
        let f = ws.editor.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cmd_l(cx);
    let got = parts(&ws, cx);
    assert_eq!(got.len(), 2, "{got:?}");
    for p in &got {
        assert!(!p.contains("SYNC TEST open") && !p.contains(&slug), "{p}");
    }
    assert!(got[0].starts_with("Read a link not shown first.\nTyped a link not shown"), "{:?}", got[0]);
    assert!(got[1].contains("[[link not shown ") && got[1].contains("| a | b |"), "{:?}", got[1]);
}

/// Ask About Selection starting inside a typed `[[…]]` to a locked note:
/// none of it goes.
#[gpui::test]
fn a_selection_starting_inside_a_typed_link_hides_it(cx: &mut TestAppContext) {
    let _g = guard("sel-inside-link");
    let (ws, one, other, cx) = open(cx);
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(one).unwrap().to_string());
    set_body(&ws, other, &format!("Typed \\[\\[{slug}|SYNC TEST open]] too."), cx);
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    cx.run_until_parked();
    lock(one);
    let text = ws.read_with(cx, |ws, cx| ws.lib(cx).get(other).unwrap().blocks[0].text.text.clone());
    let inside = text.find("SYNC").unwrap();
    select(&ws, other, (0, inside), (0, text.len()), cx);
    cmd_l(cx);
    let got = parts(&ws, cx);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(!got[0].contains("SYNC") && !got[0].contains(&slug[..8]), "{:?}", got[0]);
    assert_eq!(got[0], "a link not shown too.");
}

/// Locked and deleted on another device, both in one sync: a later
/// question in the chat has none of the words selected from that note.
#[gpui::test]
fn a_note_locked_and_deleted_elsewhere_takes_its_words_along(cx: &mut TestAppContext) {
    use learning_skills_store::{ai_marks, log};
    let _g = guard("sel-locked-deleted");
    let (ws, one, other, cx) = open(cx);
    set_body(&ws, other, "Boil the water first.", cx);
    select(&ws, other, (0, 0), (0, 21), cx);
    cmd_l(cx);
    send(&ws, "What is this?", cx);
    ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
    send(&ws, "And why?", cx);
    assert!(fresh(&ws, cx).pop().unwrap().contains("Boil the water"));
    let uid = crate::trash_ui::uid_of(other).unwrap();
    let phone = learning_skills_store::open_in_memory().unwrap();
    log::enable_sync(&phone, Some("lib")).unwrap();
    ai_marks::set_ai_level_in(&phone, &uid, ai_marks::AiLevel::Locked).unwrap();
    log::emit(&phone, learning_skills_sync::Op::NoteDeleted { uid: uid.clone() }).unwrap();
    let made: Vec<String> = phone.prepare("SELECT payload FROM pending_changes ORDER BY rowid").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
    let pulled: Vec<_> = made.iter().enumerate().map(|(i, p)| learning_skills_sync::Pulled { seq: i as u64 + 1, change: learning_skills_sync::Change::from_json(p).unwrap() }).collect();
    crate::persistence::with_conn(|c| {
        // (The hub has the note.)
        c.execute("DELETE FROM pending_changes", []).unwrap();
        learning_skills_sync::apply_batch(c, &pulled).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM cards WHERE uid = ?", [&uid], |r| r.get::<_, i64>(0)).unwrap(), 0, "gone");
    });
    send(&ws, "And now?", cx);
    let last = fresh(&ws, cx).pop().unwrap();
    assert!(last.contains("And now?") && !last.contains("Boil") && !last.contains("What is this?"), "{last}");
}

/// "SYNC TEST other" with a link to "SYNC TEST open" (`one`), a second
/// paragraph without one, and a table with one.
fn linking(ws: &Entity<Workspace>, one: DocId, other: DocId, cx: &mut VisualTestContext) -> String {
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(one).unwrap().to_string());
    set_body(ws, other, &format!("Read [[{slug}|SYNC TEST open]] first.\n\nBoil the water.\n\nTyped \\[\\[SYNC TEST open]] too.\n\n| a | b |\n| --- | --- |\n| [[{slug}|SYNC TEST open]] | 2 |"), cx);
    slug
}

fn unlock(id: DocId) {
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], false).unwrap());
}

/// A selection with a link to a note that's locked before he sends: it
/// goes, nothing is sent, and it says why. One without the link stays.
/// Nor do the link's words go with a later question.
#[gpui::test]
fn a_link_to_a_note_locked_before_sending_takes_the_selection_out(cx: &mut TestAppContext) {
    let _g = guard("sel-lock-later");
    let (ws, one, other, cx) = open(cx);
    linking(&ws, one, other, cx);
    select(&ws, other, (1, 0), (1, 15), cx);
    cmd_l(cx);
    // A link's mark (part of its words), one typed out, and a table's.
    for (from, to) in [((0, 0), (0, 9)), ((2, 0), (2, 16))] {
        select(&ws, other, from, to, cx);
        cmd_l(cx);
    }
    ws.update_in(cx, |ws, window, cx| {
        ws.editor.update(cx, |ed, _| ed.core.select_cells_to(3, (0, 0), (1, 1)));
        let f = ws.editor.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cmd_l(cx);
    assert_eq!(parts(&ws, cx).len(), 4);
    lock(one);
    send(&ws, "What is this?", cx);
    assert!(fresh(&ws, cx).is_empty(), "nothing was sent");
    assert_eq!((parts(&ws, cx), field(&ws, cx)), (vec!["Boil the water.".to_string()], "What is this?".to_string()));
    assert_eq!(notice(&ws, cx).as_deref(), Some("3 of these are locked or deleted now, or have a link to a note that\u{2019}s locked from AI now, so nothing was sent. Press Return to send without them."));
    send(&ws, "What is this?", cx);
    send(&ws, "And why?", cx);
    let sent = fresh(&ws, cx);
    assert!(sent.len() == 2 && sent[1].contains("Boil the water."));
    assert!(!sent.concat().contains("SYNC TEST open") && !sent.concat().contains("Read SYN"), "{}", sent[1]);
}

/// One selection alone: which note it's from, and which one is locked.
/// Unlocked again before he sends, it goes as it was.
#[gpui::test]
fn it_says_which_link_and_an_unlock_lets_the_selection_go(cx: &mut TestAppContext) {
    let _g = guard("sel-lock-unlock");
    let (ws, one, other, cx) = open(cx);
    linking(&ws, one, other, cx);
    let text = select(&ws, other, (0, 0), (0, 26), cx);
    assert!(text.contains("SYNC TEST open"), "{text}");
    cmd_l(cx);
    lock(one);
    unlock(one);
    send(&ws, "What is this?", cx);
    assert!(fresh(&ws, cx).pop().unwrap().contains("SYNC TEST open"));
    cmd_l_again(&ws, other, cx);
    lock(one);
    send(&ws, "And this?", cx);
    assert_eq!(fresh(&ws, cx).len(), 1, "nothing more was sent");
    assert_eq!(notice(&ws, cx).as_deref(), Some("The text from \u{201C}SYNC TEST other\u{201D} has a link to \u{201C}SYNC TEST open\u{201D}, which is locked from AI now, so nothing was sent."));
    assert!(parts(&ws, cx).is_empty());
    send(&ws, "And now?", cx);
    let last = fresh(&ws, cx).pop().unwrap();
    assert!(last.contains("And now?") && !last.contains("SYNC TEST open"), "{last}");
}

fn cmd_l_again(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) {
    select(ws, id, (0, 0), (0, 26), cx);
    cmd_l(cx);
}

/// Renamed, the link taken out of the note, or locked and deleted: the
/// selection still has the words it had.
#[gpui::test]
fn a_link_is_known_whatever_happened_since(cx: &mut TestAppContext) {
    let _g = guard("sel-lock-since");
    let (ws, one, other, cx) = open(cx);
    linking(&ws, one, other, cx);
    cmd_l_again(&ws, other, cx);
    set_body(&ws, other, "Nothing here now.", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| {
        s.library.get_mut(one).unwrap().title = learning_skills_core::RichText::plain("SYNC TEST renamed");
        crate::persistence::save_changes(&mut s.library);
    }));
    // A deleted, locked note had the linked note's slug before it.
    let chip = ws.read_with(cx, |ws, _| ws.asking_about[0].clone());
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(one).unwrap().to_string());
    crate::persistence::with_conn(|c| {
        c.execute_batch("SAVEPOINT old").unwrap();
        c.execute("INSERT INTO note_sync(uid, title, slug, deleted) VALUES ('sync-test-old', 'SYNC TEST old', ?, 1)", [&slug]).unwrap();
        c.execute("INSERT INTO meta(key, value) VALUES ('ai.locked', '[\"sync-test-old\"]') ON CONFLICT(key) DO UPDATE SET value = excluded.value", []).unwrap();
        assert!(crate::ai_lock::locked_deleted_in(c).unwrap().iter().any(|(s, _)| *s == slug));
    });
    assert_eq!(ws.read_with(cx, |ws, cx| super::locked_link(ws.lib(cx), &chip)), None);
    crate::persistence::with_conn(|c| c.execute_batch("ROLLBACK TO old; RELEASE old").unwrap());
    lock(one);
    // Deleted by a sync that isn't shown here yet: it's still in memory.
    let (chips, uid) = (ws.read_with(cx, |ws, _| ws.asking_about.clone()), crate::trash_ui::uid_of(one).unwrap());
    crate::persistence::with_conn(|c| {
        c.execute_batch("SAVEPOINT gone").unwrap();
        c.execute("UPDATE note_sync SET deleted = 1 WHERE uid = ?", [&uid]).unwrap();
        c.execute("DELETE FROM cards WHERE id = ?", [one.0 as i64]).unwrap();
    });
    assert!(ws.read_with(cx, |ws, cx| super::locked_link(ws.lib(cx), &chips[0])).is_some());
    // And its old slug given to another note by that sync.
    crate::persistence::with_conn(|c| _ = c.execute("INSERT INTO cards(id, slug, title, created_at, modified_at) VALUES (999999, ?, 'SYNC TEST new', 0, 0)", [&slug]).unwrap());
    assert!(ws.read_with(cx, |ws, cx| super::locked_link(ws.lib(cx), &chips[0])).is_some());
    crate::persistence::with_conn(|c| c.execute_batch("ROLLBACK TO gone; RELEASE gone").unwrap());
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[one], window, cx));
    cx.run_until_parked();
    send(&ws, "What is this?", cx);
    assert!(fresh(&ws, cx).is_empty() && parts(&ws, cx).is_empty());
    let why = notice(&ws, cx).unwrap();
    assert!(why.contains("has a link to \u{201C}SYNC TEST renamed\u{201D}, which is locked from AI now"), "{why}");
}

/// Ask AI About This Picture: the file waits at the message field with the
/// keys there. An AI that can't see it, a locked note, a quiz: said, and
/// nothing is handed over.
#[gpui::test]
fn a_picture_goes_to_the_field_or_it_says_why_not(cx: &mut TestAppContext) {
    let _g = guard("picture");
    let (ws, one, _, cx) = open(cx);
    let mut png = std::io::Cursor::new(Vec::new());
    ::image::RgbaImage::new(3, 2).write_to(&mut png, ::image::ImageFormat::Png).unwrap();
    let src = crate::editor::image::store_image(&png.into_inner(), "png", Some("cat")).unwrap();
    let file = crate::persistence::assets_dir().join(&src);
    let ask = |p: Provider, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.provider = p);
            let ev = crate::editor::EditorEvent::AskAboutPicture { file: file.clone(), name: "cat.png".into() };
            ws.editor.update(cx, |_, cx| cx.emit(ev));
        });
        cx.run_until_parked();
        ws.read_with(cx, |ws, cx| ws.chat.read(cx).attachments.as_ref().map_or(Vec::new(), |l| l.waiting().map(|f| f.name.clone()).collect::<Vec<_>>()))
    };
    for (p, why) in [
        (Provider::OpenRouter, super::CANT_SEE_PICTURES),
        (Provider::Ollama, super::CANT_SEE_PICTURES),
        (Provider::Local, super::CANT_SEE_PICTURES),
        (Provider::Nobody, super::PICTURE_NO_AI),
    ] {
        assert!(ask(p, cx).is_empty(), "{p:?}");
        assert_eq!(notice(&ws, cx).as_deref(), Some(why), "{p:?}");
    }
    assert_eq!(ask(Provider::Claude, cx), ["cat.png"]);
    assert!(ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window)));
    lock(one);
    assert_eq!(ask(Provider::Claude, cx).len(), 1, "not a second one");
    assert_eq!(notice(&ws, cx).as_deref(), Some("This note is locked from AI."));
}

/// A picture named "The red key.png" handed over from note `one`, with
/// Claude Code chosen.
fn hand_picture(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let mut png = std::io::Cursor::new(Vec::new());
    ::image::RgbaImage::new(3, 2).write_to(&mut png, ::image::ImageFormat::Png).unwrap();
    let src = crate::editor::image::store_image(&png.into_inner(), "png", Some("cat")).unwrap();
    let file = crate::persistence::assets_dir().join(&src);
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
        ws.editor.update(cx, |_, cx| cx.emit(crate::editor::EditorEvent::AskAboutPicture { file, name: "The red key.png".into() }));
    });
    cx.run_until_parked();
}

fn files(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).attachments.as_ref().map_or(0, |l| l.waiting().count()))
}

fn refusals(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).file_refusals.join(" "))
}

/// Its note is locked while the question waits for its turn, and the
/// question is changed and sent then: not even the picture's name goes.
#[gpui::test]
fn a_locked_notes_picture_never_goes_with_a_changed_question(cx: &mut TestAppContext) {
    let _g = guard("picture-locked");
    let (ws, one, _, cx) = open(cx);
    let (first, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    send(&ws, "first", cx);
    hand_picture(&ws, cx);
    assert_eq!(files(&ws, cx), 1);
    send(&ws, "What is this?", cx);
    let q = ws.read_with(cx, |ws, cx| ws.chat.read(cx).waiting());
    assert_eq!((q.len(), q[0].files.len()), (1, 1));
    lock(one);
    ws.update_in(cx, |ws, window, cx| ws.change_waiting(q[0].id, window, cx));
    cx.run_until_parked();
    assert_eq!(files(&ws, cx), 0);
    assert!(refusals(&ws, cx).contains("locked from AI now"), "{}", refusals(&ws, cx));
    send(&ws, "What is this?", cx);
    drop(first);
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.release_waiting(cx));
    cx.run_until_parked();
    assert!(!fresh(&ws, cx).iter().any(|p| p.contains("red key")), "{:?}", fresh(&ws, cx));
}

/// Locked with nothing else done: the message stays, the picture goes.
/// And an AI that can't see it, chosen since: nothing is sent.
#[gpui::test]
fn a_picture_is_looked_at_again_when_sent(cx: &mut TestAppContext) {
    let _g = guard("picture-again");
    let (ws, one, _, cx) = open(cx);
    hand_picture(&ws, cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Ollama));
    send(&ws, "What is this?", cx);
    assert_eq!((field(&ws, cx).as_str(), files(&ws, cx), refusals(&ws, cx).as_str()), ("What is this?", 1, super::CANT_SEE_PICTURES));
    assert!(users(&ws, cx).is_empty() && fresh(&ws, cx).is_empty());
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Claude));
    lock(one);
    send(&ws, "What is this?", cx);
    assert_eq!((files(&ws, cx), refusals(&ws, cx).as_str()), (0, crate::chat_files::NOTE_LOCKED));
    assert!(users(&ws, cx).is_empty() && fresh(&ws, cx).is_empty());
}
