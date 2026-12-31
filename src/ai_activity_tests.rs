//! The activity list and the tint (`ai_activity`, ai-control.md §2, §4),
//! in a whole `Workspace` on a temporary library: never the real one.

use super::rows;
use crate::app::Workspace;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;
use serde_json::json;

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

fn click(cx: &mut VisualTestContext, selector: String) {
    let s: &'static str = Box::leak(selector.into_boxed_str());
    let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// The AI writes note `id` (the bridge's `write_note`, ids kept).
fn write(ws: &Entity<Workspace>, id: DocId, md: &str, cx: &mut VisualTestContext) {
    let args = json!({ "id_or_slug": id.0.to_string(), "markdown": md });
    let r = ws.update_in(cx, |ws, window, cx| ws.apply_call("write_note", &args, crate::mcp::Asked::Yes, window, cx));
    assert!(matches!(r, Ok(crate::mcp::Outcome::Done(_))), "{:?}", r.map(|_| ()));
    cx.run_until_parked();
}

fn md_of(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| learning_skills_core::format::markdown::to_markdown(ws.lib(cx).get(id).unwrap()))
}

/// Settings on More AI settings, where the list is.
fn ai_page(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::AiMore), window, cx));
    cx.run_until_parked();
    // The list is the page's last.
    ws.update(cx, |ws, cx| {
        crate::settings_overlay::scroll_of(&ws.settings).scroll_to_bottom();
        cx.notify();
    });
    cx.run_until_parked();
}

fn is_drawn(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.debug_bounds(Box::leak(selector.into_boxed_str())).is_some()
}

fn listed(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<super::Row> {
    ws.read_with(cx, |ws, cx| rows(ws.lib(cx), ws.chat.read(cx)))
}

fn two_notes(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId) {
    ws.read_with(cx, |ws, cx| {
        let cur = ws.current.unwrap();
        (cur, crate::ai_journal::tests::all(ws.lib(cx)).into_iter().find(|&id| id != cur).unwrap())
    })
}

/// An AI edit to the open note: listed in plain words, with Undo, and
/// the paragraph it changed tinted (the one it left isn't).
#[gpui::test]
fn an_ai_edit_is_listed_and_what_it_changed_is_tinted(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-tint");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (cur, _) = two_notes(&ws, cx);
    write(&ws, cur, "first\n\nsecond", cx);
    write(&ws, cur, "first\n\nsecond, by the assistant", cx);
    let r = listed(&ws, cx);
    assert_eq!(r.len(), 2);
    assert!(r[0].what.starts_with("Edited 1 paragraph in \u{201C}"), "{:?}", r[0]);
    assert_eq!(r[0].undone, Some(false));
    let (kept, changed) = ws.read_with(cx, |ws, cx| {
        let ed = ws.editor.read(cx);
        (ed.flash_of(ed.core.doc.blocks[0].id), ed.flash_of(ed.core.doc.blocks[1].id))
    });
    assert!(changed > 0.5, "the changed paragraph is tinted: {changed}");
    assert_eq!(kept, 0., "the one left alone isn't");
}

/// Undo on an older line takes back
/// that action only, which then says "Undone"; the newer one stays.
#[gpui::test]
fn undo_on_a_line_takes_back_that_action_only(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-undo");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (a, b) = two_notes(&ws, cx);
    let a_before = md_of(&ws, a, cx);
    write(&ws, a, "A, by the assistant", cx);
    write(&ws, b, "B, by the assistant", cx);
    let older = listed(&ws, cx)[1].id;
    ai_page(&ws, cx);
    click(cx, format!("ai-activity-undo-{older}"));
    assert_eq!(md_of(&ws, a, cx), a_before, "the older one is undone");
    assert!(md_of(&ws, b, cx).contains("B, by the assistant"), "the newer one stays");
    let r = listed(&ws, cx);
    assert_eq!((r[0].undone, r[1].undone), (Some(false), Some(true)));
    assert!(!is_drawn(cx, format!("ai-activity-undo-{older}")), "no Undo on it any more");
}

/// ⌘Z in the note took the AI's edit back: the line says "Undone", and
/// the panel's Undo has nothing left.
#[gpui::test]
fn an_edit_undone_with_cmd_z_is_marked_undone(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-cmd-z");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (cur, _) = two_notes(&ws, cx);
    write(&ws, cur, "Rewritten by the assistant.", cx);
    assert_eq!(listed(&ws, cx)[0].undone, Some(false));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.dispatch_action(crate::editor::Undo);
    ws.update(cx, |ws, cx| ws.save_current(cx));
    cx.run_until_parked();
    assert_eq!(listed(&ws, cx)[0].undone, Some(true));
    assert!(ws.update(cx, |ws, cx| ws.undo_ai_action(cx)).is_none(), "nothing left to undo");
    // ⇧⌘Z brings it back: Undo again.
    cx.dispatch_action(crate::editor::Redo);
    ws.update(cx, |ws, cx| ws.save_current(cx));
    cx.run_until_parked();
    assert_eq!(listed(&ws, cx)[0].undone, Some(false));
}

/// A refusal and a question you kept are listed, with nothing to undo; a
/// wrong argument isn't.
#[gpui::test]
fn refusals_and_kept_questions_are_listed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-refusals");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (cur, _) = two_notes(&ws, cx);
    let title = ws.read_with(cx, |ws, cx| learning_skills_core::links::shown_title(&ws.lib(cx).get(cur).unwrap().title.text));
    crate::persistence::with_conn(|c| {
        crate::ai_lock::set_in(c, crate::ai_lock::List::HandsOff, &[cur], true).unwrap();
    });
    let args = json!({ "id_or_slug": cur.0.to_string(), "markdown": "no" });
    assert!(ws.update_in(cx, |ws, window, cx| ws.apply_call("write_note", &args, crate::mcp::Asked::No, window, cx)).is_err());
    let bad = json!({ "id_or_slug": "nope", "markdown": "no" });
    assert!(ws.update_in(cx, |ws, window, cx| ws.apply_call("write_note", &bad, crate::mcp::Asked::No, window, cx)).is_err());
    let r = listed(&ws, cx);
    assert_eq!(r.len(), 1, "the wrong argument isn't listed: {r:?}");
    assert_eq!(r[0].what, format!("Wasn\u{2019}t allowed to change \u{201C}{title}\u{201D}: it\u{2019}s hands-off"));
    assert_eq!(r[0].undone, None, "nothing to undo");
    // A question, kept.
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "ask");
    let args = json!({ "title": "Asked about" });
    let res = ws.update_in(cx, |ws, window, cx| ws.apply_call("create_note", &args, crate::mcp_bridge::asked_now(), window, cx));
    let (tx, _rx) = std::sync::mpsc::channel();
    crate::mcp_bridge::deliver(crate::mcp_bridge::Call::new("create_note", args, tx), res).expect("parked");
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "ai-ask-keep".into());
    let r = listed(&ws, cx);
    assert_eq!(r.len(), 2);
    assert!(r[0].what.starts_with("Asked: ") && r[0].what.ends_with("\u{2014} you kept it"), "{:?}", r[0]);
    assert_eq!(r[0].undone, None);
}

/// A line clicked: its note opens and what the AI changed lights up.
#[gpui::test]
fn clicking_a_line_opens_its_note_and_lights_what_changed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-click");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (_, other) = two_notes(&ws, cx);
    write(&ws, other, "Changed by the assistant.", cx);
    let id = listed(&ws, cx)[0].id;
    ai_page(&ws, cx);
    click(cx, format!("ai-activity-row-{id}"));
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(other), "its note is open");
    let lit = ws.read_with(cx, |ws, cx| {
        let ed = ws.editor.read(cx);
        ed.flash_of(ed.core.doc.blocks[0].id)
    });
    assert!(lit > 0.5, "what changed is lit: {lit}");
}

/// You and the AI changed the same paragraph: undoing it from the list
/// keeps both, and the line says so (never merged silently).
#[gpui::test]
fn an_undo_that_kept_both_versions_says_so(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-twins");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (cur, _) = two_notes(&ws, cx);
    let title = ws.read_with(cx, |ws, cx| learning_skills_core::links::shown_title(&ws.lib(cx).get(cur).unwrap().title.text));
    write(&ws, cur, "first\n\nsecond", cx);
    write(&ws, cur, "first\n\nsecond, by the assistant", cx);
    // You: in the same paragraph.
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let b = ed.core.doc.blocks[1].id;
            ed.core.sel = Some(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: b, offset: 0 }));
            ed.core.insert("mine: ");
        });
        ws.save_current(cx);
    });
    cx.run_until_parked();
    let id = listed(&ws, cx)[0].id;
    ai_page(&ws, cx);
    click(cx, format!("ai-activity-undo-{id}"));
    let r = &listed(&ws, cx)[0];
    assert_eq!(r.undone, Some(true));
    assert_eq!(r.outcome.as_deref(), Some(format!("Undone; both versions kept in \u{201C}{title}\u{201D}").as_str()));
    assert!(is_drawn(cx, format!("ai-activity-outcome-{id}")), "said under its line");
    let md = md_of(&ws, cur, cx);
    assert!(md.contains("mine: second, by the assistant") && md.contains("also edited"), "both kept: {md}");
}

/// Nothing to list: no list on the page. What another app was refused is in
/// it, what a chat was isn't. Seven: five show at first.
#[gpui::test]
fn five_show_at_first(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("ai-activity-others");
    let _turn = crate::ai_ask::tests::turn();
    crate::ai_journal::journal().entries.clear();
    let (ws, cx) = open(cx);
    let (cur, _) = two_notes(&ws, cx);
    ai_page(&ws, cx);
    assert!(!is_drawn(cx, "ai-activity".into()));
    for i in 1..=8 {
        write(&ws, cur, &format!("first\n\nsecond {i}"), cx);
    }
    {
        let mut j = crate::ai_journal::journal();
        let mut refused = |what: &str, turn| {
            let mut e = crate::ai_journal::Entry::note(what);
            e.turn = turn;
            j.push(e);
        };
        refused("SYNC TEST refused in a chat", Some(1));
        refused("SYNC TEST refused", None);
        // (Eight writes: two left out, so there are seven with that one.)
        j.entries.drain(..2);
    }
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let ids: Vec<u64> = listed(&ws, cx).iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), 7);
    let drawn = |cx: &mut VisualTestContext| ids.iter().filter(|id| is_drawn(cx, format!("ai-activity-row-{id}"))).count();
    assert_eq!(drawn(cx), 5);
    ws.update(cx, |ws, cx| {
        ws.other_changes_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(drawn(cx), 7);
}
