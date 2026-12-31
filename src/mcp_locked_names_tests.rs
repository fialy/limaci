//! A locked note that shares a name with a visible one (its title, or a
//! number that is one's id and the other's old slug): every answer the AI
//! gets is the one it would get if the locked note weren't there. Each
//! test asks the same of two libraries: one with the locked note, one
//! with it removed.

use learning_skills_core::ai_access::{AiAccess, Trust};
use learning_skills_core::format::markdown::from_markdown;
use learning_skills_core::links::NoteLink;
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Library, RichText};
use serde_json::{Value, json};

fn ctx() -> super::Ctx<'static> {
    static ASSETS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    super::Ctx { assets: ASSETS.get_or_init(|| std::env::temp_dir().join("lsk-locked-names-assets")), web_ok: false }
}

fn call(lib: &mut Library, a: &AiAccess, tool: &str, args: &Value) -> Result<String, String> {
    super::apply(lib, &ctx(), a, tool, args).map(|v| v.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"))
}

/// The placeholders' numbers out: the chat's map is shared by the tests
/// (core's tests compare the numbers).
fn same_shape(s: &str) -> String {
    let mut parts = s.split("link not shown ");
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        out.push_str("link not shown N");
        out.push_str(p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-'));
    }
    out
}

/// The same library twice: with the locked notes, and with them removed.
/// `make` gives the library and the locked notes, those under one first.
fn both(make: impl Fn() -> (Library, Vec<DocId>)) -> [(Library, AiAccess); 2] {
    let (with, locked) = make();
    let (mut without, again) = make();
    assert_eq!(locked, again);
    for &id in &locked {
        without.remove(id);
        assert!(!without.contains(id));
    }
    let a = AiAccess::new(Trust::EditsAllowed, locked, []);
    [(with, a.clone()), (without, a)]
}

/// `tool` with `args` answers alike in both, and what it answers.
fn alike(libs: &mut [(Library, AiAccess); 2], tool: &str, args: Value) -> Result<String, String> {
    let [one, two] = libs.each_mut().map(|(lib, a)| call(lib, a, tool, &args).map(|t| same_shape(&t)).map_err(|t| same_shape(&t)));
    assert_eq!(one, two, "{tool} {args}: with the locked note, and without it");
    one
}

/// "Plan" and "Child" are each a visible note and a locked one ("Child"
/// under "PLAN", so locked with it); "Linker" links to both titles in
/// every way a note can. The locked ones are made last, where a title is
/// looked up first.
fn titles() -> (Library, Vec<DocId>) {
    let mut lib = Library::new();
    let plan = lib.add_with_slug("Plan", None, "plan-seen").unwrap();
    lib.get_mut(plan).unwrap().blocks = from_markdown("What anyone may read.\n\nOn twos \u{b7} not yet \u{b7} 7 Dec 2026 \u{b7} 15 min");
    lib.add_with_slug("Child", Some(plan), "child-seen").unwrap();
    let linker = lib.add_with_slug("Linker", None, "linker").unwrap();
    let mut blocks = from_markdown("Marked [[Plan]] and [[plan|the words]] and [[PLAN#Part]].\n\n| a |\n|---|\n| cell [[Child]] |\n\nOn [[Plan]] \u{b7} solved with help \u{b7} 8 Dec 2026 \u{b7} 9 min\n\nA picture's name [[scan.png]].");
    let typed = |id: u64, kind: BlockKind, words: &str| {
        let mut b = Block::new(BlockId(id), kind);
        b.text = RichText::plain(words);
        b
    };
    blocks.push(typed(9001, BlockKind::Text, "Typed [[Plan]] and [[ child ]] and [[No such note]]."));
    let mut callout = typed(9002, BlockKind::Callout, "Called Plan");
    callout.text.update_marks(7..11, |m| m.link = Some(NoteLink::parse_target("Plan").url()));
    blocks.push(callout);
    // The ids are random: the same in both libraries.
    for (i, b) in blocks.iter_mut().enumerate() {
        b.id = BlockId(100 + i as u64);
    }
    lib.get_mut(linker).unwrap().blocks = blocks;
    let hidden = lib.add_with_slug("PLAN", None, "plan-locked").unwrap();
    lib.get_mut(hidden).unwrap().blocks = from_markdown("Zebrafish. See [[Linker]] and [[Plan]].");
    let under = lib.add_with_slug("Child", Some(hidden), "child-locked").unwrap();
    let scan = lib.add_with_slug("scan.png", None, "scan-locked").unwrap();
    (lib, vec![under, hidden, scan])
}

#[test]
fn a_link_by_a_shared_title_reads_as_if_the_locked_note_werent_there() {
    let mut libs = both(titles);
    let read = alike(&mut libs, "read_note", json!({ "id_or_slug": "linker" })).unwrap();
    assert!(read.contains("the words") && read.contains("scan.png"), "the visible note's links are shown: {read}");
    assert_eq!(read.matches("link not shown").count(), 1, "only the one to no note isn't: {read}");
    alike(&mut libs, "read_note", json!({ "id_or_slug": "linker", "blocks": true })).unwrap();
}

#[test]
fn search_finds_by_a_shared_title_as_if_the_locked_note_werent_there() {
    let mut libs = both(titles);
    for q in ["plan", "child", "typed plan", "marked", "scan", "shown", "zebrafish"] {
        let found = alike(&mut libs, "search", json!({ "query": q })).unwrap();
        assert_eq!(found.contains("\"linker\""), !matches!(q, "zebrafish"), "{q}: {found}");
    }
}

#[test]
fn practice_history_names_a_shared_title_as_if_the_locked_note_werent_there() {
    let mut libs = both(titles);
    for note in ["linker", "plan-seen"] {
        let found = alike(&mut libs, "practice_history", json!({ "note": note, "links": true })).unwrap();
        assert!(found.contains("8 Dec 2026") && found.contains("7 Dec 2026"), "{note}: {found}");
        assert!(!found.contains("link not shown"), "{note}: {found}");
    }
}

/// Lists, and what's refused: a title isn't an id or slug for any tool.
#[test]
fn lists_and_refusals_are_alike() {
    let mut libs = both(titles);
    alike(&mut libs, "list_notes", json!({})).unwrap();
    alike(&mut libs, "list_notes", json!({ "parent": "plan-seen" })).unwrap();
    for s in ["PLAN", "Child", "plan-locked", "child-locked", "scan.png"] {
        for (tool, args) in [
            ("read_note", json!({ "id_or_slug": s })),
            ("list_notes", json!({ "parent": s })),
            ("write_note", json!({ "id_or_slug": s, "markdown": "x" })),
            ("append_to_note", json!({ "id_or_slug": s, "markdown": "x" })),
            ("create_note", json!({ "title": "New", "parent": s })),
            ("delete_note", json!({ "id_or_slug": s })),
            ("view_image", json!({ "id_or_slug": s })),
            ("add_svg", json!({ "note": s, "svg": "<svg/>" })),
            ("practice_history", json!({ "note": s })),
        ] {
            assert!(alike(&mut libs, tool, args).unwrap_err().starts_with("no such"), "{tool} {s}");
        }
    }
}

/// The AI writes links itself, by title and by a locked note's slug, and
/// reads them back.
#[test]
fn what_it_writes_reads_back_alike() {
    let mut libs = both(titles);
    let md = "New [[Plan]], [[child|kid]], [[plan-locked]] and [[scan.png]].";
    alike(&mut libs, "append_to_note", json!({ "id_or_slug": "plan-seen", "markdown": md })).unwrap();
    alike(&mut libs, "write_note", json!({ "id_or_slug": "child-seen", "markdown": md })).unwrap();
    for s in ["plan-seen", "child-seen"] {
        let read = alike(&mut libs, "read_note", json!({ "id_or_slug": s })).unwrap();
        assert!(read.contains("kid") && !read.contains("plan-locked"), "{read}");
    }
}

/// "Shown" has the old slug that is the locked note's id.
fn numbers() -> (Library, Vec<DocId>) {
    let mut lib = Library::new();
    lib.add_with_slug("One", None, "one").unwrap();
    lib.add_with_slug("Two", None, "two").unwrap();
    let hidden = lib.add_with_slug("Hidden", None, "hidden").unwrap();
    let shown = lib.add_with_slug("Shown", None, hidden.0.to_string()).unwrap();
    lib.get_mut(shown).unwrap().blocks = from_markdown("Its words.\n\nOn twos \u{b7} not yet \u{b7} 7 Dec 2026");
    for (i, b) in lib.get_mut(shown).unwrap().blocks.iter_mut().enumerate() {
        b.id = BlockId(100 + i as u64);
    }
    (lib, vec![hidden])
}

#[test]
fn a_slug_that_is_a_locked_notes_id_is_found() {
    let mut libs = both(numbers);
    let n = "3";
    assert!(libs[0].1.is_locked(DocId(3)), "the locked note is the third");
    let read = alike(&mut libs, "read_note", json!({ "id_or_slug": n })).unwrap();
    assert!(read.contains("Its words."), "{read}");
    alike(&mut libs, "list_notes", json!({ "parent": n })).unwrap();
    alike(&mut libs, "practice_history", json!({ "note": n })).unwrap();
    assert!(alike(&mut libs, "view_image", json!({ "id_or_slug": n })).unwrap_err().contains("no pictures"));
    alike(&mut libs, "append_to_note", json!({ "id_or_slug": n, "markdown": "Added." })).unwrap();
    for (lib, a) in &libs {
        let shown = lib.id_for_slug(n).unwrap();
        assert!(lib.get(shown).unwrap().blocks.iter().any(|b| b.text.text == "Added."));
        assert!(lib.get(DocId(3)).is_none_or(|d| d.blocks.is_empty()), "the locked note is never written");
        // A command's note, and the question asked, are the visible one's.
        let p = super::plan(lib, a, "run_command", &json!({ "id": "note.rename", "args": { "note": n, "title": "x" } })).unwrap();
        assert_eq!(p.notes, vec![shown]);
        assert!(p.question.contains("Shown") && !p.question.contains("Hidden"), "{}", p.question);
    }
    alike(&mut libs, "delete_note", json!({ "id_or_slug": n })).unwrap();
    assert!(libs[0].0.contains(DocId(3)), "the locked note is never deleted");
}
