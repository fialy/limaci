//! A tool switched off in Settings is offered to no AI and refused to
//! every one, a chat that's open included; everything else goes on.
//! Temporary libraries only, and never a real `claude`.

use super::*;
use crate::agent_panel::{ClaudeEvent, Line};
use crate::app::{Provider, Workspace};
use crate::chat::RunEvent;
use crate::mcp_bridge::{Call, route_call};
use crate::settings::{Change, Settings};
use crate::settings_overlay::{Section, open_settings};
use crate::web_pages::{ASK_KEY, KEY, TOOL as APPROVE, Web};
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

fn save(name: &'static str, on: bool) {
    crate::persistence::write_setting(|c| Change::AiTool(name, on).write_in(c)).unwrap();
}

fn load() -> Settings {
    Settings::load_in(&crate::persistence::open().unwrap())
}

/// What Claude Code's tool server lists, and the text-only models get.
fn lists() -> (Vec<String>, Vec<String>) {
    let names = |v: Vec<Value>| v.iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    (names(crate::mcp::listed()), names(crate::mcp::tool_specs_pub()))
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "edits");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(1800.)));
    cx.run_until_parked();
    (ws, cx)
}

/// A call as it comes from any AI (the socket's, or a turn's in the app):
/// its answer, or `None` when it's parked for the person's yes.
fn call(tool: &str, args: Value, cx: &mut VisualTestContext) -> Option<Result<Vec<Value>, String>> {
    let (reply, got) = std::sync::mpsc::channel();
    let c = Call::new(tool, args, reply);
    gpui::TestAppContext::update(cx, |cx| route_call(c, cx));
    cx.run_until_parked();
    got.try_recv().ok()
}

fn is_off(r: Option<Result<Vec<Value>, String>>, what: &str) {
    let e = r.unwrap_or_else(|| panic!("{what}: asked about, not refused")).expect_err(what);
    assert!(refused(&e).is_some(), "{what}: {e}");
}

fn turn(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> async_channel::Sender<RunEvent> {
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::Claude;
            c.fake_runs.push_back(rx);
        });
        ws.set_agent_text("Tidy my notes", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert!(busy(ws, cx));
    tx
}

fn busy(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).busy())
}

fn note(ws: &Entity<Workspace>, title: &str, cx: &mut VisualTestContext) -> learning_skills_core::DocId {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let id = s.library.create_note(title, None).unwrap();
            crate::persistence::save_changes(&mut s.library);
            id
        })
    })
}

fn settings(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| open_settings(ws, Some(Section::AiMore), window, cx));
    cx.run_until_parked();
}

fn press(tool: &str, cx: &mut VisualTestContext) {
    let id: &'static str = format!("setting-tool-{tool}").leak();
    // From the page's top: an earlier press may have scrolled past it.
    let card = cx.debug_bounds("settings-card").expect("Settings is open").center();
    cx.simulate_event(gpui::ScrollEvent { position: card, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(20000.))), ..Default::default() });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    crate::settings_overlay::tests::down_to(cx, id);
    let at = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't drawn")).center();
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
}

/// A tool added to the app without a section or a description fails here.
/// (It would still be on the page, under "Other", by its bare name.)
#[test]
fn every_tool_served_has_a_section_a_name_and_a_description() {
    let all = all();
    let mut seen = BTreeSet::new();
    for name in served() {
        let t = all.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} isn't on the page"));
        assert!(WORDS.iter().any(|w| w.name == name), "{name} has no words in ai_tools::WORDS");
        assert!(GROUPS.contains(&t.group) && t.group != OTHER, "{name} has no section");
        assert!(!t.title.is_empty() && t.title != name && t.about.ends_with('.'), "{name}: {t:?}");
        assert!(seen.insert(t.title), "{name}: two tools are called {}", t.title);
    }
    assert_eq!(all.len(), served().count());
    assert_eq!(WORDS.len(), served().count(), "words for a tool there isn't");
    // Each section's tools are together: the page counts on it.
    let mut groups: Vec<_> = all.iter().map(|t| GROUPS.iter().position(|g| *g == t.group).unwrap()).collect();
    assert!(groups.is_sorted(), "{groups:?}");
    groups.dedup();
    assert_eq!(groups, [0, 1, 2, 3, 4]);
}

#[test]
fn a_tool_without_words_is_still_on_the_page() {
    assert_eq!(words("brand_new"), t("brand_new", OTHER, "brand_new", "A tool the assistant has."));
}

/// The ones he switches on himself, on.
fn opt_in() {
    OPT_IN.iter().for_each(|t| save(t, true));
}

/// Nothing saved: every tool is on but the ones he switches on himself.
#[test]
fn everything_is_on_until_its_switched_off() {
    let _dir = crate::persistence::TestDir::new("ai-tools-default");
    crate::persistence::write_meta("x", "y");
    assert_eq!(load().ai_tools_off, BTreeSet::from(OPT_IN.map(String::from)));
    let (claude, text) = lists();
    assert_eq!(claude.len(), crate::mcp::TOOLS.len() - OPT_IN.len());
    assert_eq!(text.len(), claude.len() - 1, "all but view_image");
    assert_eq!(web_offered(), "WebSearch,WebFetch");
    assert_eq!(prompt_line(), "");
    for name in served() {
        assert_eq!(check(name).is_ok(), !OPT_IN.contains(&name), "{name}");
    }
}

/// Past chats: off until he switches it on, whatever else is saved, and
/// off again; no list has it and no prompt names it meanwhile.
#[test]
fn a_tool_he_switches_on_himself_starts_off() {
    let _dir = crate::persistence::TestDir::new("ai-tools-opt-in");
    let tool = crate::past_chats::TOOL;
    let prompts = || [crate::app::compose_ollama_prompt(None), crate::app::compose_prompt(None, None, "hi", crate::app::PromptMode::Fresh { history: None, web: false })];
    let is_on = |on: bool| {
        crate::persistence::drop_cached_conn();
        assert_eq!(check(tool).is_ok(), on);
        assert_eq!(check_in(&crate::persistence::open().unwrap(), tool).is_ok(), on);
        assert_eq!(load().ai_tools_off.contains(tool), !on);
        let (claude, text) = lists();
        assert_eq!((claude.iter().any(|n| n == tool), text.iter().any(|n| n == tool)), (on, on));
        assert!(prompts().iter().all(|p| p.contains(tool) == on));
    };
    is_on(false);
    crate::persistence::write_meta(OFF_KEY, "search,from_a_newer_version");
    is_on(false);
    save(tool, true);
    is_on(true);
    save("read_note", false);
    is_on(true);
    assert!(check("read_note").is_err() && check("search").is_err());
    save(tool, false);
    is_on(false);
    assert_eq!(crate::persistence::read_meta(OFF_KEY).as_deref(), Some("from_a_newer_version,read_note,search"), "as it was, but for what was switched");
}

/// What's off is saved by name, read back after a restart, and a name
/// this version doesn't know is kept.
#[test]
fn the_choice_is_saved_and_read_back() {
    let _dir = crate::persistence::TestDir::new("ai-tools-saved");
    crate::persistence::write_meta(OFF_KEY, "+search_chats,from_a_newer_version");
    save("delete_note", false);
    save("search", false);
    crate::persistence::drop_cached_conn();
    let off = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<BTreeSet<_>>();
    assert_eq!(load().ai_tools_off, off(&["delete_note", "from_a_newer_version", "search"]));
    assert!(check("delete_note").is_err() && check("read_note").is_ok());
    save("delete_note", true);
    assert_eq!(load().ai_tools_off, off(&["from_a_newer_version", "search"]));
    assert_eq!(check("delete_note"), Ok(()));
    assert!(prompt_line().contains(": search."), "{}", prompt_line());
}

/// Each of the app's tools, switched off while a chat is open: gone from
/// both lists, and the call the chat still makes is refused, with nothing
/// changed. The others go on, and on again it works.
#[gpui::test]
fn a_tool_off_is_not_offered_and_refused_in_an_open_chat(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-open-chat");
    opt_in();
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST tools", cx).0.to_string();
    let _tx = turn(&ws, cx);
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>";
    let args = |tool: &str| match tool {
        "list_notes" | "get_context" | "list_commands" => json!({}),
        "search" => json!({ "query": "SYNC" }),
        "create_note" => json!({ "title": "SYNC TEST made" }),
        "run_command" => json!({ "id": "note.rename", "args": { "note": id, "title": "SYNC TEST renamed" } }),
        "add_svg" => json!({ "note": id, "svg": svg }),
        "add_page" => json!({ "note": id, "title": "T", "html": "<!DOCTYPE html><title>T</title></html>" }),
        "insert_after_block" | "replace_block" => json!({ "id_or_slug": id, "block": 1, "markdown": "SYNC TEST added" }),
        "find_pictures" => json!({ "query": "scales" }),
        "add_web_picture" => json!({ "note": id, "picture": "1" }),
        crate::attachments::TOOL => json!({ "file": 1 }),
        crate::past_chats::TOOL => json!({ "query": "SYNC" }),
        _ => json!({ "id_or_slug": id, "markdown": "SYNC TEST added" }),
    };
    let state = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| format!("{:?}", crate::ai_journal::tests::all(ws.lib(cx)).iter().map(|&i| ws.lib(cx).get(i).map(|d| (d.title.text.clone(), learning_skills_core::format::markdown::to_markdown(d)))).collect::<Vec<_>>()));
    let before = state(cx);
    for &tool in crate::mcp::TOOLS {
        save(tool, false);
        let (claude, text) = lists();
        assert!(!claude.iter().chain(&text).any(|n| n == tool), "{tool} is still offered");
        assert_eq!(claude.len(), crate::mcp::TOOLS.len() - 1, "only {tool} is gone");
        is_off(call(tool, args(tool), cx), tool);
        assert!(crate::ai_ask::question().is_none(), "{tool}: nobody is asked about it");
        assert_eq!(state(cx), before, "{tool} changed something");
        let other = if tool == "list_notes" { "search" } else { "list_notes" };
        assert!(matches!(call(other, args(other), cx), Some(Ok(_))), "{other} goes on without {tool}");
        save(tool, true);
    }
    assert!(busy(&ws, cx), "the chat goes on");
    assert!(matches!(call("create_note", args("create_note"), cx), Some(Ok(_))), "on again, it works");
    // Said in the activity list, by its name on the page.
    let said = crate::ai_journal::journal().entries.iter().any(|e| format!("{e:?}").contains("Delete a note") && format!("{e:?}").contains("switched off"));
    assert!(said);
}

/// The app closed (Neovim's Claude, a terminal's): the same.
#[test]
fn without_the_app_a_tool_off_is_refused_too() {
    let _dir = crate::persistence::TestDir::new("ai-tools-direct");
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "edits");
    let conn = crate::persistence::open().unwrap();
    let cx = crate::mcp::Ctx { assets: std::path::Path::new("/nonexistent"), web_ok: false };
    let make = || crate::mcp::direct_in(&conn, &cx, "create_note", &json!({ "title": "SYNC TEST direct" }), 1);
    save("create_note", false);
    assert_eq!(refused(&make().unwrap_err()), Some("\u{201C}Make a note\u{201D}"));
    assert_eq!(crate::persistence::read_library(&conn).unwrap().len(), 0);
    save("create_note", true);
    make().unwrap();
    assert_eq!(crate::persistence::read_library(&conn).unwrap().len(), 1);
}

/// Asked, then switched off: a yes to the older question does nothing.
#[gpui::test]
fn a_yes_after_the_switch_went_off_changes_nothing(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-late-yes");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST keep me", cx);
    let _tx = turn(&ws, cx);
    let (reply, got) = std::sync::mpsc::channel();
    let c = Call::new("delete_note", json!({ "id_or_slug": id.0.to_string() }), reply);
    let asked = gpui::TestAppContext::update(cx, |cx| route_call(c, cx)).expect("a delete asks");
    save("delete_note", false);
    ws.update_in(cx, |ws, window, cx| {
        use crate::ai_ask::{Answer, AskHost, settle};
        assert!(settle(asked, Answer::Yes, |tool, args| ws.apply_answered(tool, args, window, cx)));
    });
    is_off(got.try_recv().ok(), "delete_note");
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).is_some()), "still there");
}

/// The app's commands that do what a tool does go with that tool: not
/// listed, and refused, with `run_command` itself still on.
#[gpui::test]
fn a_command_that_does_a_tools_work_goes_with_it(cx: &mut TestAppContext) {
    use crate::app::commands::COMMANDS;
    use learning_skills_core::ai_access::Effect;
    // One that writes and has no tool of its own is named here, on purpose.
    for c in COMMANDS.iter().filter(|c| c.ai && c.effect == Effect::Edit) {
        assert!(same_as(c.id).is_some() || ["note.rename", "note.move"].contains(&c.id), "{}: which switch is it under?", c.id);
    }
    let _dir = crate::persistence::held_test_dir("ai-tools-commands");
    let (ws, cx) = open(cx);
    let _tx = turn(&ws, cx);
    let count = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    let before = count(cx);
    for id in ["note.new", "edit.insert_at_cursor", "edit.add_after", "edit.replace_selection"] {
        assert!(COMMANDS.iter().any(|c| c.id == id && c.ai), "{id} is one of the AI's commands");
        let tool = same_as(id).unwrap();
        let listed = |cx: &mut VisualTestContext| call("list_commands", json!({}), cx).unwrap().unwrap()[0]["text"].as_str().unwrap().contains(&format!("\"{id}\""));
        assert!(listed(cx), "{id}");
        save(tool, false);
        assert!(!listed(cx), "{id} is still listed without {tool}");
        is_off(call("run_command", json!({ "id": id, "args": { "markdown": "SYNC TEST", "block": "1" } }), cx), id);
        save(tool, true);
    }
    assert_eq!(count(cx), before);
    save("create_note", false);
    assert!(matches!(call("run_command", json!({ "id": "search.open" }), cx), Some(Ok(_))), "the others go on");
}

/// A web search asked about, then switched off: a yes doesn't make it.
#[gpui::test]
fn a_yes_to_a_search_after_the_switch_went_off_is_a_no(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-late-search");
    crate::persistence::write_meta(KEY, "1");
    crate::persistence::write_meta(ASK_KEY, "1");
    let (ws, cx) = open(cx);
    let _tx = turn(&ws, cx);
    let v = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let parts = ws.read_with(cx, |ws, cx| ws.chat.read(cx).search_allowed(&json!({ "query": "scales" })));
        serde_json::from_str::<Value>(parts[0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(v(&ws, cx)["behavior"], "allow");
    save("WebSearch", false);
    assert_eq!(v(&ws, cx)["behavior"], "deny");
}

/// The web's two, each by itself: not in what Claude Code is started
/// with, and its question is answered no. With both off there's no web.
#[gpui::test]
fn each_web_tool_goes_by_itself(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-web");
    crate::persistence::write_meta(KEY, "1");
    crate::persistence::write_meta(ASK_KEY, "1");
    let (ws, cx) = open(cx);
    let started = || {
        let p = std::path::Path::new("/x");
        let a: Vec<String> = [crate::chat::claude_command(p, p, p, Web::now()), crate::live::live_command(p, p, Web::now())]
            .iter()
            .map(|c| {
                let a: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
                a[a.iter().position(|x| x == "--tools").unwrap() + 1].clone()
            })
            .collect();
        assert_eq!(a[0], a[1], "typed and Live");
        a[0].clone()
    };
    let _tx = turn(&ws, cx);
    let ask = |tool: &str, cx: &mut VisualTestContext| {
        let input = json!({ "query": "scales", "url": "https://example.org/" });
        let r = call(APPROVE, json!({ "tool_name": tool, "input": input }), cx).expect("answered at once");
        serde_json::from_str::<Value>(r.unwrap()[0]["text"].as_str().unwrap()).unwrap()
    };
    save("WebSearch", false);
    assert_eq!(started(), "WebFetch");
    let v = ask("WebSearch", cx);
    assert!(v["behavior"] == "deny" && refused(v["message"].as_str().unwrap()).is_some(), "{v}");
    save("WebSearch", true);
    save("WebFetch", false);
    assert_eq!(started(), "WebSearch");
    let v = ask("WebFetch", cx);
    assert!(v["behavior"] == "deny" && refused(v["message"].as_str().unwrap()).is_some(), "{v}");
    save("WebSearch", false);
    assert_eq!((started().as_str(), Web::now()), ("", Web::Off));
    assert!(!lists().0.iter().any(|n| n == APPROVE), "nothing to ask about");
}

/// Claude Code keeps the web tools it was started with: a reply that has
/// one switched off stops, and says why. Another tool stops nothing.
#[gpui::test]
fn a_web_tool_off_stops_the_reply_that_has_it(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-web-stop");
    crate::persistence::write_meta(KEY, "1");
    let (ws, cx) = open(cx);
    settings(&ws, cx);
    let tx = turn(&ws, cx);
    press("delete_note", cx);
    press("delete_note", cx);
    assert!(busy(&ws, cx));
    press("WebFetch", cx);
    assert!(!busy(&ws, cx));
    let said = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter(|l| matches!(l, Line::System(t) if t == crate::web_pages::TOOL_TURNED_OFF)).count());
    assert_eq!(said, 1);
    drop(tx);
    // On again: a running reply goes on (it has it from the next message).
    let tx = turn(&ws, cx);
    press("WebFetch", cx);
    assert!(busy(&ws, cx));
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Result { text: "ok".into(), is_error: false, session: None, resume_failed: false })).unwrap();
    cx.run_until_parked();
}

/// Live keeps the web it was started with, also when another AI answered
/// since (which leaves the chat's own `web_run` off): it stops too.
/// (The session is a program that does nothing.)
#[gpui::test]
fn a_web_tool_off_stops_a_live_that_has_it(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-web-live");
    crate::persistence::write_meta(KEY, "1");
    let (ws, cx) = open(cx);
    settings(&ws, cx);
    for (web, stops) in [(Web::Off, false), (Web::On, true), (Web::Ask, true)] {
        save("WebSearch", true);
        let (tx, _rx) = async_channel::unbounded();
        let session = crate::live::LiveSession::spawn(std::path::Path::new("/usr/bin/true"), std::path::Path::new("none.json"), web, tx).unwrap();
        ws.update(cx, |ws, cx| {
            ws.live_on = true;
            ws.live_session = Some(session.into());
            ws.chat.update(cx, |c, _| c.web_run = Web::Off);
        });
        save("WebSearch", false);
        ws.update(cx, |ws, cx| ws.web_changed(true, cx));
        cx.run_until_parked();
        assert_eq!(ws.read_with(cx, |ws, _| ws.live_on), !stops, "{web:?}");
    }
}

/// Every tool has its row and its switch in Settings › AI › Tools; a click
/// saves it, the next look shows it, and the web's two wait for web search.
#[gpui::test]
fn each_switch_in_settings_saves_its_tool(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-page");
    opt_in();
    let (ws, cx) = open(cx);
    settings(&ws, cx);
    press("WebSearch", cx);
    assert!(load().ai_tools_off.is_empty(), "greyed while web search is off");
    crate::persistence::write_meta(KEY, "1");
    ws.update_in(cx, crate::settings_overlay::close_settings);
    settings(&ws, cx);
    for (n, t) in all().iter().enumerate() {
        press(t.name, cx);
        assert_eq!(load().ai_tools_off.len(), n + 1, "{}", t.name);
        assert!(check(t.name).is_err(), "{}", t.name);
    }
    ws.update_in(cx, crate::settings_overlay::close_settings);
    settings(&ws, cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.settings.values.ai_tools_off.len()), all().len(), "shown off when opened again");
    press("read_note", cx);
    assert_eq!(check("read_note"), Ok(()));
}

/// Every tool off: the person's own commands work as ever.
#[gpui::test]
fn the_app_itself_goes_on_with_every_tool_off(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-by-hand");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST by hand", cx);
    for name in served() {
        save(name, false);
    }
    use crate::app::commands::By;
    ws.update_in(cx, |ws, window, cx| {
        ws.run_command("note.open", &json!({ "note": id.0.to_string() }), By::User, window, cx).unwrap();
        ws.run_command("note.rename", &json!({ "note": id.0.to_string(), "title": "SYNC TEST renamed" }), By::User, window, cx).unwrap();
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| (ws.current, ws.lib(cx).get(id).unwrap().title.text.clone())), (Some(id), "SYNC TEST renamed".into()));
}

/// Switches that can't be read: no call is made, rather than any.
#[test]
fn switches_that_cant_be_read_refuse_every_call() {
    let _dir = crate::persistence::TestDir::new("ai-tools-unreadable");
    std::fs::write(crate::persistence::db_path(), b"not a library").unwrap();
    assert_eq!(check("read_note"), Err(UNREADABLE.to_string()));
    assert_eq!(web_offered(), "");
}

/// Ollama's kept history starts with the tools' words: made again.
#[gpui::test]
fn a_switch_makes_the_kept_history_new(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("ai-tools-history");
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.history_for = Some((Provider::Ollama, "h".into(), "m".into()))));
    settings(&ws, cx);
    press("search", cx);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).history_for.is_none()));
    assert!(crate::app::compose_ollama_prompt(None).contains("switched these tools off in Settings: search."));
}

/// What a locked note hides, and a number that could be two notes, are
/// handled alike whichever tools are off: a tool that's off is refused as
/// off, and the ones here that take a note keep to every rule. (Each tool
/// by itself: `mcp_numbers_tests`, `mcp_locked_names_tests`.)
#[test]
fn locks_and_numbers_hold_whichever_tools_are_off() {
    let _dir = crate::persistence::TestDir::new("ai-tools-locks");
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "edits");
    let conn = crate::persistence::open().unwrap();
    let mut lib = learning_skills_core::Library::new();
    // "Two" has the id 2, "Slugged" the old slug "2".
    for (title, slug, words) in [("Linker", "linker", "See [[Plan]] and [[SYNC TEST hidden]]."), ("Two", "two", "Two's words."), ("Slugged", "2", "Slugged's words."), ("Plan", "plan-seen", "For all.")] {
        let id = lib.add_with_slug(title, None, slug).unwrap();
        lib.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(words);
    }
    // Typed, not picked: the title is looked up at each read.
    let mut typed = learning_skills_core::Block::new(learning_skills_core::BlockId(9001), learning_skills_core::BlockKind::Text);
    typed.text = learning_skills_core::RichText::plain("See [[Plan]] and [[SYNC TEST hidden]].");
    lib.get_mut(learning_skills_core::DocId(1)).unwrap().blocks = vec![typed];
    let locked = [("Plan", "1"), ("SYNC TEST hidden", "hidden")].map(|(title, slug)| lib.add_with_slug(title, None, slug).unwrap());
    crate::persistence::save_changes_in(&conn, &mut lib, 1).unwrap();
    crate::ai_lock_ui::set_in(&conn, &locked, true).unwrap();
    let cx = crate::mcp::Ctx { assets: std::path::Path::new("/nonexistent"), web_ok: false };
    let call = |tool: &str, args: Value| crate::mcp::direct_in(&conn, &cx, tool, &args, 2).map(|v| v.iter().filter_map(|c| c["text"].as_str()).collect::<String>());
    let texts = || crate::persistence::read_library(&conn).unwrap().roots().iter().map(|&id| crate::persistence::read_library(&conn).unwrap().get(id).unwrap().blocks.clone()).collect::<Vec<_>>();
    let read = call("read_note", json!({ "id_or_slug": "linker" })).unwrap();
    let p = read[read.find("[[link not shown ").expect("not shown")..].split_inclusive("]]").next().unwrap().to_string();
    let before = texts();
    let every: Vec<&'static str> = crate::mcp::TOOLS.to_vec();
    let mut offs: Vec<Vec<&'static str>> = vec![vec![]];
    offs.extend(every.iter().map(|t| vec![*t]));
    offs.extend(["read_note", "append_to_note", "write_note", "practice_history"].map(|kept| every.iter().copied().filter(|t| *t != kept).collect()));
    for off in offs {
        off.iter().for_each(|t| save(t, false));
        let rule = |tool: &str, args: Value, holds: &dyn Fn(&Result<String, String>) -> bool| {
            let r = call(tool, args);
            match &r {
                Err(e) if off.contains(&tool) => assert!(refused(e).is_some(), "{tool} is off: {e}"),
                _ => assert!(!off.contains(&tool) && holds(&r), "{tool} with {off:?} off: {r:?}"),
            }
        };
        // The title a visible note shares shows; the locked note's never.
        rule("read_note", json!({ "id_or_slug": "linker" }), &|r| r.as_ref().is_ok_and(|t| t.contains("[Plan]]") && t.contains(&p) && !t.contains("hidden")));
        // Nor is it the number's other note: 1 is the one it may see.
        rule("read_note", json!({ "id_or_slug": "1" }), &|r| r.as_ref().is_ok_and(|t| t.contains("Linker")));
        // A number that could be two notes is asked about.
        for (tool, key) in [("read_note", "id_or_slug"), ("append_to_note", "id_or_slug"), ("write_note", "id_or_slug"), ("practice_history", "note")] {
            rule(tool, json!({ key: "2", "markdown": "x" }), &|r| r.as_ref().is_err_and(|e| e.contains("id:2") && e.contains("slug:2")));
        }
        // A link not shown never goes where its words would show.
        for tool in ["append_to_note", "write_note"] {
            rule(tool, json!({ "id_or_slug": "id:2", "markdown": format!("`{p}`") }), &|r| r.as_ref().is_err_and(|e| e.contains("can't go where it was put")));
        }
        assert_eq!(texts(), before, "nothing was changed");
        off.iter().for_each(|t| save(t, true));
    }
}
