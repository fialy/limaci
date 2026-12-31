//! A number that could name two notes (one's id is the other's old slug):
//! no tool guesses. It does nothing and says which notes it could be, and
//! `id:5` or `slug:5` names each. With one of the two locked, every answer
//! is the one there'd be if that note weren't there.

use learning_skills_core::ai_access::{AiAccess, Trust};
use learning_skills_core::format::markdown::from_markdown;
use learning_skills_core::{BlockId, DocId, Library};
use serde_json::{Value, json};

const N: &str = "2";
const NUMBERED: DocId = DocId(2);
const SLUGGED: DocId = DocId(3);
const OTHER: DocId = DocId(1);

/// "Other" (1), "Numbered" (2), and "Slugged" (3), whose slug is "2".
fn library() -> Library {
    let mut lib = Library::new();
    for (title, slug, id) in [("Other", "other", OTHER), ("Numbered", "numbered", NUMBERED), ("Slugged", N, SLUGGED)] {
        assert_eq!(lib.add_with_slug(title, None, slug), Some(id));
        let blocks = &mut lib.get_mut(id).unwrap().blocks;
        *blocks = from_markdown(&format!("Words of {title}.\n\nOn {title} \u{b7} not yet \u{b7} 7 Dec 2026"));
        for (i, b) in blocks.iter_mut().enumerate() {
            b.id = BlockId(100 + i as u64);
        }
    }
    lib
}

fn access(locked: &[DocId]) -> AiAccess {
    AiAccess::new(Trust::EditsAllowed, locked.iter().copied(), [])
}

fn call(lib: &mut Library, a: &AiAccess, tool: &str, args: &Value) -> Result<String, String> {
    static ASSETS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let cx = super::Ctx { assets: ASSETS.get_or_init(|| std::env::temp_dir().join("lsk-numbers-assets")), web_ok: false };
    super::apply(lib, &cx, a, tool, args).map(|v| v.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"))
}

/// Every tool that takes a note, naming it `s`.
fn calls(s: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("read_note", json!({ "id_or_slug": s })),
        ("list_notes", json!({ "parent": s })),
        ("practice_history", json!({ "note": s })),
        ("view_image", json!({ "id_or_slug": s })),
        ("write_note", json!({ "id_or_slug": s, "markdown": "Written." })),
        ("append_to_note", json!({ "id_or_slug": s, "markdown": "Added." })),
        ("insert_after_block", json!({ "id_or_slug": s, "block": "100", "markdown": "Put in." })),
        ("replace_block", json!({ "id_or_slug": s, "block": "100", "markdown": "In its place." })),
        ("add_svg", json!({ "note": s, "svg": "<svg/>" })),
        ("create_note", json!({ "title": "New", "parent": s })),
        ("delete_note", json!({ "id_or_slug": s, "recursive": true })),
    ]
}

/// The commands that take a note, planned: which notes they'd act on.
fn planned(lib: &Library, a: &AiAccess, s: &str) -> Vec<Result<Vec<DocId>, String>> {
    [
        json!({ "id": "note.rename", "args": { "note": s, "title": "x" } }),
        json!({ "id": "note.move", "args": { "note": s } }),
        json!({ "id": "note.move", "args": { "note": "other", "parent": s } }),
        json!({ "id": "note.open", "args": { "note": s } }),
    ]
    .iter()
    .map(|args| super::plan(lib, a, "run_command", args).map(|p| p.notes))
    .collect()
}

/// Every note, for "nothing was done".
fn all(lib: &Library) -> Vec<(DocId, learning_skills_core::Document, Vec<DocId>)> {
    (1..20).map(DocId).filter_map(|id| Some((id, lib.get(id)?.clone(), lib.children(id).to_vec()))).collect()
}

#[test]
fn a_number_that_could_be_two_notes_is_never_guessed() {
    let mut lib = library();
    let a = access(&[]);
    let before = all(&lib);
    let mut said = Vec::new();
    for (tool, args) in calls(N) {
        said.push(call(&mut lib, &a, tool, &args).expect_err(tool));
        assert_eq!(all(&lib), before, "{tool} changed something");
    }
    said.extend(planned(&lib, &a, N).into_iter().map(|r| r.unwrap_err()));
    for e in said {
        assert!(e.contains("more than one note") && e.contains("nothing was done"), "{e}");
        assert!(e.contains("id:2 is \u{201C}Numbered\u{201D}") && e.contains("id:3 is \u{201C}Slugged\u{201D}"), "{e}");
        assert!(!e.contains("Other"), "{e}");
    }
}

/// `id:` and `slug:` name one note each, and what's clear works as before.
#[test]
fn each_way_to_say_which_reaches_just_that_note() {
    let a = access(&[]);
    for (s, id, title) in [("id:2", NUMBERED, "Numbered"), ("slug:2", SLUGGED, "Slugged"), ("id:3", SLUGGED, "Slugged"), ("3", SLUGGED, "Slugged"), ("numbered", NUMBERED, "Numbered"), ("slug:numbered", NUMBERED, "Numbered"), ("1", OTHER, "Other")] {
        let read = call(&mut library(), &a, "read_note", &json!({ "id_or_slug": s })).unwrap();
        assert!(read.contains(&format!("Words of {title}.")), "{s}: {read}");
        let found = call(&mut library(), &a, "practice_history", &json!({ "note": s })).unwrap();
        assert!(found.contains(title), "{s}: {found}");
        for (tool, args) in [
            ("write_note", json!({ "id_or_slug": s, "markdown": "Written." })),
            ("append_to_note", json!({ "id_or_slug": s, "markdown": "Added." })),
            ("insert_after_block", json!({ "id_or_slug": s, "block": "100", "markdown": "Put in." })),
            ("replace_block", json!({ "id_or_slug": s, "block": "100", "markdown": "In its place." })),
        ] {
            let mut lib = library();
            call(&mut lib, &a, tool, &args).unwrap();
            for (other, doc, _) in all(&library()) {
                assert_eq!(lib.get(other) == Some(&doc), other != id, "{tool} {s}: {other:?}");
            }
        }
        let mut lib = library();
        call(&mut lib, &a, "create_note", &json!({ "title": "New", "parent": s })).unwrap();
        assert_eq!(lib.children(id).len(), 1, "{s}");
        call(&mut lib, &a, "delete_note", &json!({ "id_or_slug": s, "recursive": true })).unwrap();
        let left: Vec<DocId> = all(&lib).into_iter().map(|(id, ..)| id).collect();
        assert_eq!(left, [OTHER, NUMBERED, SLUGGED].into_iter().filter(|&d| d != id).collect::<Vec<_>>(), "{s}");
        for p in planned(&library(), &a, s) {
            assert_eq!(p.unwrap().last(), Some(&id), "{s}");
        }
    }
}

/// Not a note: another way to write a number, a title alone, an unknown
/// one after `id:` or `slug:`.
#[test]
fn what_names_no_note_is_still_no_such_note() {
    let a = access(&[]);
    for s in ["02", "+2", "id:02", "id:9", "slug:3", "slug:id:2", "id:numbered", "id:", "slug:", "Numbered", "9"] {
        for (tool, args) in calls(s) {
            assert!(call(&mut library(), &a, tool, &args).unwrap_err().starts_with("no such"), "{tool} {s}");
        }
    }
}

/// Every tool, command and way to name them, one of the two locked:
/// alike with it there and with it removed, and it is never touched.
#[test]
fn with_one_of_them_locked_it_is_as_if_it_werent_there() {
    for (locked, left) in [(NUMBERED, SLUGGED), (SLUGGED, NUMBERED)] {
        let a = access(&[locked]);
        for s in [N, "id:2", "slug:2", "3", "id:3", "numbered"] {
            for (tool, args) in calls(s) {
                let (mut with, mut without) = (library(), library());
                without.remove(locked);
                let (one, two) = (call(&mut with, &a, tool, &args), call(&mut without, &a, tool, &args));
                if ["create_note", "add_svg"].contains(&tool) && one.is_ok() {
                    // The new slug, or the picture's block id, is random.
                    assert!(two.is_ok(), "{tool} {s}");
                } else {
                    assert_eq!(one, two, "{tool} {s}");
                }
                assert_eq!(with.get(locked), library().get(locked), "{tool} {s}");
                assert!(!format!("{one:?}").contains("more than one"), "{tool} {s}");
            }
            let mut without = library();
            without.remove(locked);
            assert_eq!(planned(&library(), &a, s), planned(&without, &a, s), "{s}");
        }
        let read = call(&mut library(), &a, "read_note", &json!({ "id_or_slug": N })).unwrap();
        assert!(read.contains(&format!("\"id\": {}", left.0)), "the one left is clear: {read}");
    }
}

/// A link's words can be a title that is a number: also unsure, unless
/// that note is locked.
#[test]
fn a_title_that_is_the_number_makes_it_unsure() {
    let mut lib = library();
    let year = lib.add_with_slug("1", None, "year").unwrap();
    let e = call(&mut lib, &access(&[]), "read_note", &json!({ "id_or_slug": "1" })).unwrap_err();
    assert!(e.contains("id:1 is \u{201C}Other\u{201D}") && e.contains(&format!("id:{} is \u{201C}1\u{201D}", year.0)), "{e}");
    assert!(call(&mut lib, &access(&[]), "read_note", &json!({ "id_or_slug": "id:1" })).unwrap().contains("Words of Other."));
    assert!(call(&mut lib, &access(&[year]), "read_note", &json!({ "id_or_slug": "1" })).unwrap().contains("Words of Other."));
}

/// The prompts name the open note so that a number is never unsure.
#[test]
fn the_prompts_name_the_open_note_by_id() {
    let note = crate::ai_lock::OpenNote::Shown { id: NUMBERED, slug: "numbered".into(), title: "Numbered".into(), markdown: String::new() };
    let mode = crate::app::PromptMode::Fresh { history: None, web: false };
    assert!(crate::app::compose_prompt(Some(&note), None, "hi", mode).contains("target `id:2`"));
    let small = crate::app::compose_ollama_prompt(Some(&note));
    assert_eq!(small.matches("`id:2`").count(), 2, "adding, and practice_history: {small}");
    // Adding is the tool that only adds, named before the one that rewrites.
    let at = |s: &str| small.find(s).unwrap_or_else(|| panic!("{s}: {small}"));
    assert!(at("Add to a note → `append_to_note` (the current note is `id:2`)") < at("Rewrite a whole note → `write_note`"));
}
