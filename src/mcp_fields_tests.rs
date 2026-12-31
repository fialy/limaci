//! Words the AI sends in a field a tool doesn't have, or in another shape
//! than text, are refused with the right field's name: never dropped while
//! the answer says it worked. Made-up notes, in memory.

use learning_skills_core::ai_access::{AiAccess, Trust};
use learning_skills_core::format::markdown::from_markdown;
use learning_skills_core::{BlockId, DocId, Library};
use serde_json::{Value, json};

fn library() -> (Library, DocId) {
    let mut lib = Library::new();
    let id = lib.create_note("SYNC TEST open", None).unwrap();
    lib.get_mut(id).unwrap().blocks = from_markdown("First line.\n\nSecond line.");
    for (i, b) in lib.get_mut(id).unwrap().blocks.iter_mut().enumerate() {
        b.id = BlockId(100 + i as u64);
    }
    (lib, id)
}

fn call(lib: &mut Library, tool: &str, args: &Value) -> Result<String, String> {
    let dir = std::env::temp_dir().join("lsk-fields-assets");
    let cx = super::Ctx { assets: &dir, web_ok: false };
    match super::apply_checked(lib, &cx, &AiAccess::new(Trust::EditsAllowed, [], []), tool, args, super::Asked::Yes)? {
        super::Outcome::Done(v) => Ok(v.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")),
        super::Outcome::Ask(q) => Err(format!("asked: {q}")),
    }
}

/// Every note's title and words.
fn all(lib: &Library) -> Vec<(String, Vec<String>)> {
    let mut v: Vec<_> = lib.roots().iter().flat_map(|&r| learning_skills_core::ai_access::with_descendants(lib, r)).map(|i| lib.get(i).unwrap()).map(|d| (d.title.text.clone(), d.blocks.iter().map(|b| b.text.text.clone()).collect())).collect();
    v.sort();
    v
}

#[test]
fn a_new_notes_text_under_another_name_is_refused_and_no_note_is_made() {
    for name in ["content", "text", "body", "blocks"] {
        let (mut lib, _) = library();
        let before = all(&lib);
        let e = call(&mut lib, "create_note", &json!({ "title": "SYNC TEST new", name: "Words that matter." })).expect_err(name);
        assert!(e.contains(&format!("no field \u{201C}{name}\u{201D}")) && e.contains("\u{201C}markdown\u{201D}") && e.contains("nothing was changed"), "{e}");
        assert!(!e.contains("Words that matter"), "{e}");
        assert_eq!(all(&lib), before, "{name}");
    }
}

#[test]
fn a_new_notes_text_in_another_shape_is_refused_and_no_note_is_made() {
    for shape in [json!(["Words."]), json!({ "text": "Words." }), json!(5), json!(true)] {
        let (mut lib, _) = library();
        let before = all(&lib);
        let e = call(&mut lib, "create_note", &json!({ "title": "SYNC TEST new", "markdown": shape })).expect_err("another shape");
        assert!(e.contains("\u{201C}markdown\u{201D} must be text") && e.contains("nothing was changed"), "{e}");
        assert_eq!(all(&lib), before, "{shape}");
    }
}

/// A parent that isn't text would have put the note at the top level.
#[test]
fn a_new_notes_parent_that_is_not_text_is_refused() {
    let (mut lib, id) = library();
    let before = all(&lib);
    let e = call(&mut lib, "create_note", &json!({ "title": "SYNC TEST new", "parent": id.0 })).expect_err("a number");
    assert!(e.contains("\u{201C}parent\u{201D} must be text"), "{e}");
    assert_eq!(all(&lib), before);
}

/// `null` is a field left out: some models send every field.
#[test]
fn null_is_left_out() {
    let (mut lib, _) = library();
    call(&mut lib, "create_note", &json!({ "title": "SYNC TEST new", "parent": null, "markdown": null })).unwrap();
    assert_eq!(lib.len(), 2);
}

#[test]
fn every_writing_tool_refuses_a_field_it_does_not_have() {
    let n = library().1.0.to_string();
    for (tool, mut args) in [
        ("write_note", json!({ "id_or_slug": n, "markdown": "New." })),
        ("append_to_note", json!({ "id_or_slug": n, "markdown": "New." })),
        ("insert_after_block", json!({ "id_or_slug": n, "block": "100", "markdown": "New." })),
        ("replace_block", json!({ "id_or_slug": n, "block": "100", "markdown": "New." })),
        ("create_note", json!({ "title": "SYNC TEST new" })),
        ("delete_note", json!({ "id_or_slug": n })),
        ("add_svg", json!({ "note": n, "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"/>" })),
        (crate::web_finds::ADD, json!({ "note": n, "picture": "x" })),
        ("add_page", json!({ "note": n, "title": "T", "html": "<!DOCTYPE html><html><head><title>T</title></head><body></body></html>" })),
        ("run_command", json!({ "id": "note.move" })),
    ] {
        let (mut lib, _) = library();
        let before = all(&lib);
        args["explanation"] = json!("Also this.");
        let e = call(&mut lib, tool, &args).expect_err(tool);
        assert!(e.contains(&format!("{tool}: no field \u{201C}explanation\u{201D}")), "{tool}: {e}");
        assert_eq!(all(&lib), before, "{tool}");
    }
}

/// Ids as numbers, where the tools read them so.
#[test]
fn an_id_may_be_a_number_where_the_tool_reads_one() {
    for (tool, args) in [
        ("replace_block", json!({ "id_or_slug": "1", "block": 100, "markdown": "New." })),
        ("add_svg", json!({ "note": 1, "svg": "<svg/>", "after_block": 100 })),
        (crate::web_finds::ADD, json!({ "note": 1, "picture": 910020, "after_block": 100 })),
    ] {
        assert_eq!(super::check_fields(tool, &args), Ok(()), "{tool}");
    }
}

/// A drawing's caption that isn't text was left out without a word.
#[test]
fn a_caption_that_is_not_text_is_refused() {
    let (mut lib, id) = library();
    let e = call(&mut lib, "add_svg", &json!({ "note": id.0.to_string(), "svg": "<svg/>", "caption": ["A line."] })).expect_err("a list");
    assert!(e.contains("\u{201C}caption\u{201D} must be text"), "{e}");
}

#[test]
fn a_note_made_with_only_a_title_says_it_is_empty() {
    let (mut lib, _) = library();
    for args in [json!({ "title": "SYNC TEST a" }), json!({ "title": "SYNC TEST b", "markdown": " " }), json!({ "title": "SYNC TEST c", "markdown": "# SYNC TEST c" })] {
        let v: Value = serde_json::from_str(&call(&mut lib, "create_note", &args).unwrap()).unwrap();
        assert!(v["id"].is_u64() && v["slug"].is_string());
        assert_eq!(v["empty"].as_str(), Some("The note has only its title. If it should have text, add it with append_to_note."), "{args}");
    }
    let v: Value = serde_json::from_str(&call(&mut lib, "create_note", &json!({ "title": "SYNC TEST d", "markdown": "Words." })).unwrap()).unwrap();
    assert!(v.get("empty").is_none(), "{v}");
}

#[test]
fn a_new_note_without_a_title_is_refused_and_nothing_is_lost() {
    for title in [json!(""), json!("  \n"), Value::Null] {
        let (mut lib, _) = library();
        let before = all(&lib);
        let e = call(&mut lib, "create_note", &json!({ "title": title, "markdown": "Words that matter." })).expect_err("no title");
        assert!(e.starts_with("title required") && e.contains("no note was made") && e.contains("same text"), "{e}");
        assert_eq!(all(&lib), before);
    }
}

/// An untitled note the AI writes in is named by its first words, in the
/// same change: one Undo takes both back.
#[test]
fn a_note_without_a_title_gets_one_from_what_the_ai_writes() {
    for (tool, args, want) in [
        ("write_note", json!({ "markdown": "# The **Rust** book\n\nmore" }), "The Rust book"),
        ("append_to_note", json!({ "markdown": "Third." }), "First line."),
        ("insert_after_block", json!({ "block": "100", "markdown": "Between." }), "First line."),
        ("replace_block", json!({ "block": "100", "markdown": "Other words" }), "Other words"),
    ] {
        for title in ["", "  ", "Mine"] {
            let (mut lib, id) = library();
            lib.set_title(id, title);
            let before = lib.get(id).unwrap().clone();
            let snap = crate::ai_journal::Snapshot::take(&lib, &[id]);
            let mut args = args.clone();
            args["id_or_slug"] = json!(id.0.to_string());
            let said = call(&mut lib, tool, &args).unwrap();
            let want = if title == "Mine" { "Mine" } else { want };
            assert_eq!(lib.get(id).unwrap().title.text, want, "{tool}");
            assert_eq!(said.contains("It had no title"), title != "Mine", "{tool}: {said}");
            assert_eq!(said.contains(&format!("\u{201C}{want}\u{201D}")), title != "Mine", "{tool}: {said}");
            assert!(snap.entry(&lib).is_some(), "one change");
            assert_ne!(lib.get(id).unwrap().blocks, before.blocks, "{tool}");
        }
    }
    // Nothing to name it by.
    let (mut lib, id) = library();
    lib.set_title(id, "");
    call(&mut lib, "write_note", &json!({ "id_or_slug": id.0.to_string(), "markdown": "```\nlet x = 1;\nlet y = 2;\n```" })).unwrap();
    assert_eq!(lib.get(id).unwrap().title.text, "");
}

/// A link to a locked note, sent back as it was shown, names nothing.
#[test]
fn the_title_the_ai_causes_never_has_a_locked_notes_name() {
    let (mut lib, id) = library();
    let locked = lib.create_note("Hidden diary", None).unwrap();
    let slug = lib.slug(locked).unwrap().to_string();
    lib.set_title(id, "");
    lib.get_mut(id).unwrap().blocks = from_markdown(&format!("See [[{slug}|Hidden diary]] today\n\nSecond"));
    let access = AiAccess::new(Trust::EditsAllowed, [locked], []);
    let dir = std::env::temp_dir().join("lsk-fields-assets");
    let cx = super::Ctx { assets: &dir, web_ok: false };
    let mut run = |tool: &str, args: Value| match super::apply_checked(&mut lib, &cx, &access, tool, &args, super::Asked::Yes) {
        Ok(super::Outcome::Done(v)) => v[0]["text"].as_str().unwrap().to_string(),
        other => panic!("{other:?}"),
    };
    let said = run("append_to_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "more" }));
    assert!(said.contains("\u{201C}See today\u{201D}") && !said.contains("Hidden"), "{said}");
    assert!(!run("list_notes", json!({})).contains("Hidden"));
    assert_eq!(lib.get(id).unwrap().title.text, "See today");
}

/// Made under a note without a title: the AI is told to name that one. One
/// it may not see or change gives the same refusal, titled or not.
#[test]
fn a_parent_without_a_title_is_said_only_when_the_ai_may_change_it() {
    let (mut lib, id) = library();
    let args = json!({ "title": "Child", "parent": id.0.to_string(), "markdown": "x" });
    assert!(!call(&mut lib, "create_note", &args).unwrap().contains("no title"));
    lib.set_title(id, "");
    let said = call(&mut lib, "create_note", &args).unwrap();
    assert!(said.contains("has no title") && said.contains("note.rename"), "{said}");
    assert_eq!(lib.children(id).len(), 2);
    let dir = std::env::temp_dir().join("lsk-fields-assets");
    let cx = super::Ctx { assets: &dir, web_ok: false };
    for access in [AiAccess::new(Trust::EditsAllowed, [id], []), AiAccess::new(Trust::EditsAllowed, [], [id])] {
        let e = super::apply_checked(&mut lib, &cx, &access, "create_note", &args, super::Asked::Yes).unwrap_err();
        assert!(!e.contains("no title") && !e.contains("note.rename"), "{e}");
    }
    assert_eq!(lib.children(id).len(), 2);
}

/// The title alone was taken out as doubled: the block went, and the
/// answer said it was replaced.
#[test]
fn a_block_is_not_lost_to_the_notes_own_title() {
    for (tool, mut args) in [
        ("replace_block", json!({ "block": "100" })),
        ("insert_after_block", json!({ "block": "100" })),
        ("append_to_note", json!({})),
    ] {
        let (mut lib, id) = library();
        let before = all(&lib);
        args["id_or_slug"] = json!(id.0.to_string());
        args["markdown"] = json!("# SYNC TEST open\n");
        let e = call(&mut lib, tool, &args).expect_err(tool);
        assert!(e.contains("the note\u{2019}s own title") && e.contains("nothing was changed"), "{e}");
        assert_eq!(all(&lib), before, "{tool}");
        // With more after it, the rest goes in, as before.
        args["markdown"] = json!("# SYNC TEST open\n\nThird line.");
        call(&mut lib, tool, &args).unwrap();
        assert!(all(&lib)[0].1.contains(&"Third line.".to_string()), "{tool}");
    }
    // Empty markdown still takes a block out.
    let (mut lib, id) = library();
    call(&mut lib, "replace_block", &json!({ "id_or_slug": id.0.to_string(), "block": "100", "markdown": "" })).unwrap();
    assert_eq!(all(&lib)[0].1, ["Second line."]);
}

/// Markdown that no text comes from: a blank written out, or the note's
/// title written as a link to itself.
#[test]
fn a_block_is_not_lost_to_words_that_dont_show() {
    for tool in ["replace_block", "insert_after_block"] {
        for md in [Some("&nbsp;"), None] {
            let (mut lib, id) = library();
            let md = md.map_or_else(|| format!("# [[{}]]", lib.slug(id).unwrap()), String::from);
            let before = all(&lib);
            let e = call(&mut lib, tool, &json!({ "id_or_slug": id.0.to_string(), "block": "100", "markdown": md })).expect_err(&md);
            assert!(e.contains("nothing was changed"), "{e}");
            assert_eq!(all(&lib), before, "{tool} {md}");
        }
    }
}

/// A field left out as `null` holds no words, whatever its name.
#[test]
fn an_unknown_field_that_is_null_is_left_out() {
    let (mut lib, _) = library();
    call(&mut lib, "create_note", &json!({ "title": "SYNC TEST n", "content": null })).unwrap();
}

/// The same for a whole note's text, new or written over: refused before
/// anyone is asked. Its title alone is as it was: that note is emptied
/// only after a yes.
#[test]
fn a_whole_note_is_not_lost_to_words_that_dont_show() {
    let md = "&nbsp;";
    let (mut lib, id) = library();
    let before = all(&lib);
    for (tool, args) in [
        ("write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": md })),
        ("append_to_note", json!({ "id_or_slug": id.0.to_string(), "markdown": md })),
        ("create_note", json!({ "title": "SYNC TEST new", "markdown": md })),
    ] {
        assert_eq!(call(&mut lib, tool, &args).expect_err(tool), super::NOTHING_IN_IT);
        assert_eq!(all(&lib), before, "{tool}");
    }
    for md in ["", "# SYNC TEST open", "---", "- ", "Words.\n\n[1]: https://example.com/source"] {
        super::plan(&lib, &AiAccess::new(Trust::EditsAllowed, [], []), "write_note", &json!({ "id_or_slug": id.0.to_string(), "markdown": md })).unwrap_or_else(|e| panic!("{md}: {e}"));
    }
}

/// A link definition that no link uses is words: they go in.
#[test]
fn an_unused_link_definition_is_written_as_it_is() {
    for md in ["[TODO]: revise", "[1]: https://example.com/source"] {
        for (tool, at) in [("replace_block", 0), ("insert_after_block", 1), ("append_to_note", 2)] {
            let (mut lib, id) = library();
            let mut args = json!({ "id_or_slug": id.0.to_string(), "block": "100", "markdown": md });
            if tool == "append_to_note" {
                args.as_object_mut().unwrap().remove("block");
            }
            call(&mut lib, tool, &args).unwrap();
            assert_eq!(all(&lib)[0].1[at], md, "{tool}");
        }
        let (mut lib, id) = library();
        call(&mut lib, "write_note", &json!({ "id_or_slug": id.0.to_string(), "markdown": format!("First line.\n\n{md}") })).unwrap();
        assert_eq!(all(&lib)[0].1, ["First line.", md]);
    }
}
