//! "Break this skill into pieces": every assistant is told the steps, the
//! steps name tools that exist, and one Undo takes the whole tree back.
use super::{ASK, RULE};
use crate::ai_journal::{self, Applying};
use crate::app::{PromptMode, Workspace, compose_ollama_prompt, compose_prompt};
use crate::mcp::{Asked, Outcome};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;
use serde_json::{Value, json};

#[test]
fn every_assistant_is_told_to_make_a_note_for_each_piece() {
    let claude = compose_prompt(None, None, ASK, PromptMode::Fresh { history: None, web: false });
    assert!(claude.contains(RULE) && claude.ends_with(ASK));
    // The tools it needs are among those it may use.
    let only = claude.split_once("The ONLY tools you may use").unwrap().1.split_once(')').unwrap().0;
    assert!(["list_notes", "create_note", "run_command"].iter().all(|t| only.contains(t)), "{only}");
    assert!(compose_ollama_prompt(None).contains(RULE));
}

/// "Break machine learning into pieces" on a blank note, or on one about
/// something else: what the message names is the skill, before the title
/// and the text; an untitled note is named after it, and a title stays.
#[test]
fn a_skill_named_in_the_message_comes_first() {
    let step = |n: &str| RULE.lines().find(|l| l.starts_with(n)).unwrap_or_else(|| panic!("{n}"));
    let a = step("a. ");
    let at = |w: &str| a.find(w).unwrap_or_else(|| panic!("{w}: {a}"));
    assert!(at("names in the message comes first") < at("title says") && at("title says") < at("text says") && at("text says") < at("ask which skill and change nothing"), "{a}");
    let c = step("c. ");
    assert!(c.contains("name it after the skill"), "{c}");
    assert!(c.contains("A title the user gave stays, also when the message names another skill"), "{c}");
}

/// What the steps name is there, with those arguments.
#[test]
fn the_steps_name_real_tools_and_arguments() {
    let specs = crate::mcp::tool_specs_pub();
    let has = |tool: &str, arg: &str| specs.iter().any(|t| t["name"] == tool && t["inputSchema"]["properties"].get(arg).is_some());
    assert!(has("list_notes", "parent") && has("create_note", "parent"));
    assert!(has("run_command", "id") && has("run_command", "args"));
    let rename = crate::app::commands::COMMANDS.iter().find(|c| c.id == "note.rename").expect("the command");
    assert!(rename.ai && ["note", "title"].iter().all(|a| rename.args.iter().any(|x| x.name == *a)));
}

fn call(ws: &Entity<Workspace>, turn: u64, tool: &str, args: Value, cx: &mut VisualTestContext) {
    let _t = Applying::new(Some(turn));
    let out = ws.update_in(cx, |ws, window, cx| ws.apply_call(tool, &args, Asked::No, window, cx));
    cx.run_until_parked();
    assert!(matches!(out, Ok(Outcome::Done(_))), "{tool}: {out:?}");
}

/// The steps as the tools do them: an untitled note gets its title, six
/// notes come under it in the order they were made, and the turn's one
/// Undo takes the notes and the title back and leaves the text.
#[gpui::test]
fn one_undo_takes_the_whole_tree_back(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("break-skill-undo");
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "edits");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    ai_journal::journal().entries.clear();
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    let skill = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("", None).unwrap();
            sh.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("Bake bread");
            crate::persistence::save_changes(&mut sh.library);
            id
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.open(skill, window, cx));
    cx.run_until_parked();
    let seen = |cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, cx| {
            let lib = ws.lib(cx);
            let title = |id: DocId| lib.get(id).unwrap().title.text.clone();
            (title(skill), lib.get(skill).unwrap().blocks[0].text.text.clone(), lib.children(skill).iter().map(|&c| title(c)).collect::<Vec<_>>())
        })
    };
    let before = seen(cx);
    assert_eq!(before, (String::new(), "Bake bread".to_string(), vec![]));
    let pieces = ["Weigh and mix", "Knead", "First rise", "Shape", "Second rise", "Bake"];
    let turn = ai_journal::new_turn();
    let id = skill.0.to_string();
    call(&ws, turn, "run_command", json!({ "id": "note.rename", "args": { "note": id, "title": "Bake bread" } }), cx);
    for p in pieces {
        call(&ws, turn, "create_note", json!({ "title": p, "parent": id, "markdown": "What it is.\n\nPractise it once." }), cx);
    }
    assert_eq!(seen(cx), ("Bake bread".to_string(), "Bake bread".to_string(), pieces.map(String::from).to_vec()), "in the order made");
    assert_eq!(ws.update(cx, |ws, cx| ws.undo_ai_turn(turn, cx)), 7);
    cx.run_until_parked();
    assert_eq!(seen(cx), before);
}
