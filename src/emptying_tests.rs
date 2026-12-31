//! An AI's edit that empties a note, or takes out most of it, asks first;
//! ordinary rewriting doesn't. Made-up notes in memory only.

use crate::ai_journal::{Applying, new_turn};
use crate::mcp::{Asked, Ctx, Outcome, apply_checked};
use learning_skills_core::ai_access::{AiAccess, Trust};
use learning_skills_core::{DocId, Library, format::markdown};
use serde_json::{Value, json};

const LINES: [&str; 8] = ["Snails have thousands of teeth.", "They sleep for a long time.", "They move on one foot.", "Their shell grows with them.", "They like wet evenings.", "Some live in the sea.", "They lay eggs in soil.", "They see very little."];

fn note(lib: &mut Library) -> DocId {
    let id = lib.create_note("Snails", None).unwrap();
    lib.get_mut(id).unwrap().blocks = markdown::from_markdown(&LINES.join("\n\n"));
    id
}

fn call(lib: &mut Library, trust: Trust, tool: &str, args: Value, asked: Asked) -> Result<Option<String>, String> {
    let assets = std::env::temp_dir().join("lsa-emptying-none");
    let hands_off: [DocId; 0] = [];
    match apply_checked(lib, &Ctx { assets: &assets, web_ok: false }, &AiAccess::new(trust, hands_off, hands_off), tool, &args, asked)? {
        Outcome::Done(_) => Ok(None),
        Outcome::Ask(q) => Ok(Some(q)),
    }
}

/// `write_note`, at "edits allowed": the question, if it asks.
fn write(lib: &mut Library, id: DocId, md: &str, asked: Asked) -> Option<String> {
    call(lib, Trust::EditsAllowed, "write_note", json!({ "id_or_slug": format!("id:{}", id.0), "markdown": md }), asked).unwrap()
}

fn text(lib: &Library, id: DocId) -> String {
    markdown::to_markdown(lib.get(id).unwrap())
}

#[test]
fn emptying_a_note_asks_and_changes_nothing_until_yes() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    let id = note(&mut lib);
    let was = text(&lib, id);
    // Empty, only the title again, or only what can't be seen.
    for md in ["", "# Snails", "\u{200b}\u{2060} \u{3164}"] {
        assert_eq!(write(&mut lib, id, md, Asked::No).as_deref(), Some("Let the assistant empty \u{201C}Snails\u{201D}?"), "{md:?}");
    }
    assert_eq!(write(&mut lib, id, ".", Asked::No).as_deref(), Some("Let the assistant take out most of \u{201C}Snails\u{201D}?"));
    assert_eq!(text(&lib, id), was, "nothing changed while it asks");
    assert_eq!(write(&mut lib, id, "", Asked::Yes), None);
    assert_eq!(crate::emptying::size(&lib.get(id).unwrap().blocks), 0, "done on a yes");
}

#[test]
fn a_no_from_the_settings_comes_before_the_question() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    let id = note(&mut lib);
    let args = json!({ "id_or_slug": format!("id:{}", id.0), "markdown": "" });
    assert!(call(&mut lib, Trust::ReadOnly, "write_note", args.clone(), Asked::No).unwrap_err().contains("may only read"));
    assert_eq!(call(&mut lib, Trust::EditsAllowed, "write_note", args, Asked::Busy).unwrap_err(), crate::mcp::WAITING);
}

#[test]
fn rewriting_and_shortening_do_not_ask() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    let id = note(&mut lib);
    let all = LINES.join("\n\n");
    for md in [all.replace("They", "Snails"), format!("{all}\n\nOne more."), LINES[..4].join("\n\n"), LINES[..3].join("\n\n")] {
        assert_eq!(write(&mut lib, id, &md, Asked::No), None, "{md}");
    }
    // A new answer starts from the note as it is then.
    let _t = Applying::new(Some(new_turn()));
    assert_eq!(write(&mut lib, id, LINES[0], Asked::No), None);
}

#[test]
fn many_small_steps_in_one_answer_ask_as_one_big_one() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    let id = note(&mut lib);
    let began = crate::emptying::size(&lib.get(id).unwrap().blocks);
    let mut asked = None;
    for _ in 0..LINES.len() {
        let block = lib.get(id).unwrap().blocks[0].id.0;
        asked = call(&mut lib, Trust::EditsAllowed, "replace_block", json!({ "id_or_slug": format!("id:{}", id.0), "block": block, "markdown": "" }), Asked::No).unwrap();
        if asked.is_some() {
            break;
        }
    }
    assert!(asked.is_some(), "one block at a time asks too");
    assert!(crate::emptying::size(&lib.get(id).unwrap().blocks) * crate::emptying::LEFT >= began, "before too little is left");
    // Adding something first doesn't get around it.
    let end = text(&lib, id);
    assert_eq!(write(&mut lib, id, &format!("{end}\n\n{}", "filler ".repeat(200)), Asked::No), None);
    assert!(write(&mut lib, id, "", Asked::No).is_some());
}

#[test]
fn what_the_ai_wrote_in_this_answer_is_its_own() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    assert_eq!(call(&mut lib, Trust::EditsAllowed, "create_note", json!({ "title": "Plan", "markdown": LINES.join("\n\n") }), Asked::No).unwrap(), None);
    let made = lib.roots()[0];
    assert_eq!(write(&mut lib, made, "Again.", Asked::No), None, "a note it just made");
    // A person's words that came in meanwhile aren't.
    lib.get_mut(made).unwrap().blocks = markdown::from_markdown(&LINES.join("\n\n"));
    let args = json!({ "id_or_slug": format!("id:{}", made.0), "markdown": "" });
    assert_eq!(call(&mut lib, Trust::EditsAllowed, "write_note", args.clone(), Asked::No).unwrap_err(), crate::mcp::known::NOTE_CHANGED, "not read since: refused before any question");
    call(&mut lib, Trust::EditsAllowed, "read_note", args, Asked::No).unwrap();
    assert!(write(&mut lib, made, "", Asked::No).is_some());
}

/// Another program's calls, which are no turn's.
#[test]
fn a_call_without_a_turn_asks_too() {
    let _t = Applying::new(None);
    let mut lib = Library::new();
    let id = note(&mut lib);
    assert!(write(&mut lib, id, "", Asked::No).is_some());
}

#[test]
fn pictures_tables_and_nested_lines_count() {
    let blocks = markdown::from_markdown("![a snail](snail.png)");
    assert!(crate::emptying::size(&blocks) > 0);
    assert_eq!(crate::emptying::size(&markdown::from_markdown("| ab | c |\n|---|---|\n| d | e |")), 5);
    assert_eq!(crate::emptying::size(&markdown::from_markdown("> ab\n> cd")), 4);
}

/// Rows of pictures the note never had don't stand in for its words; its
/// own picture counts, once.
#[test]
fn made_up_pictures_do_not_fill_a_note() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    let id = note(&mut lib);
    let row = |md: &str| vec![md; 60].join("\n\n");
    assert!(write(&mut lib, id, &row("![.](https://a.example/s.png)"), Asked::No).is_some());
    let first = lib.get(id).unwrap().blocks[0].id.0;
    for b in lib.get(id).unwrap().blocks.iter().skip(1).map(|b| b.id.0).collect::<Vec<_>>() {
        let args = json!({ "id_or_slug": format!("id:{}", id.0), "block": b, "markdown": "" });
        call(&mut lib, Trust::EditsAllowed, "replace_block", args, Asked::Yes).unwrap();
    }
    let _t = Applying::new(Some(new_turn()));
    let args = json!({ "id_or_slug": format!("id:{}", id.0), "block": first, "markdown": row("![](https://a.example/s.png)") });
    assert!(call(&mut lib, Trust::EditsAllowed, "replace_block", args, Asked::No).unwrap().is_some(), "nor in a block's place");
    lib.get_mut(id).unwrap().blocks = markdown::from_markdown("![a snail](snail.png)\n\nIt sleeps for a long time.");
    let _t = Applying::new(Some(new_turn()));
    assert_eq!(write(&mut lib, id, "![a snail](snail.png)", Asked::No), None, "its own picture is most of it");
}

/// A yes to another question (at "Ask each time", every edit's) for a
/// change that leaves enough isn't a yes to emptying.
#[test]
fn a_yes_to_another_question_changes_no_measure() {
    let _t = Applying::new(Some(new_turn()));
    let mut lib = Library::new();
    let id = note(&mut lib);
    assert_eq!(write(&mut lib, id, &LINES[..3].join("\n\n"), Asked::Yes), None);
    assert!(write(&mut lib, id, LINES[0], Asked::No).is_some(), "still measured against how it was");
}
