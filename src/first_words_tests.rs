#![allow(clippy::single_range_in_vec_init)] // One link's place.

use super::*;
use learning_skills_core::RichText;
use learning_skills_core::format::markdown::from_markdown;

fn b(id: u64, kind: BlockKind, text: &str) -> Block {
    let mut b = Block::new(BlockId(id), kind);
    b.text = RichText::plain(text);
    b
}

/// With one note, "Rust", that the AI may see.
fn titled(blocks: &[Block]) -> Option<String> {
    let mut lib = Library::new();
    lib.create_note("Rust", None).unwrap();
    title_from(&lib, &AiAccess::default(), blocks)
}

fn t(text: &str) -> Option<String> {
    titled(&[b(1, BlockKind::Text, text)])
}

#[test]
fn the_first_block_with_words_gives_them_plain() {
    assert_eq!(titled(&from_markdown("```rust\nlet x = 1;\n```\n\n| a | b |\n|---|---|\n| c | d |\n\n---\n\n## The **bold** _plan_ for `rust`\n\nmore")).as_deref(), Some("The bold plan for rust"));
    for md in ["- milk", "1. milk", "- [ ] milk", "> milk", "milk"] {
        assert_eq!(titled(&from_markdown(md)).as_deref(), Some("milk"), "{md}");
    }
    assert_eq!(titled(&from_markdown("```\nonly code\n```")), None);
    let picture = b(1, BlockKind::Image { src: "x.png".into(), alt: Some("a cat".into()), width: None }, "");
    let file = b(2, BlockKind::File { path: "a.pdf".into(), name: "a.pdf".into() }, "a.pdf");
    let sound = b(3, BlockKind::Audio { src: "a.m4a".into(), duration_s: 1. }, "Lesson");
    assert_eq!(titled(&[picture.clone(), file.clone(), sound.clone()]), None);
    assert_eq!(titled(&[picture, file, sound, b(4, BlockKind::Text, "words")]).as_deref(), Some("words"));
    assert_eq!(titled(&[]), None);
}

#[test]
fn blanks_are_single_and_only_the_first_line_counts() {
    assert_eq!(t("  a \t\u{a0} b  ").as_deref(), Some("a b"));
    assert_eq!(t(" \n\n first line\nsecond").as_deref(), Some("first line"));
    assert_eq!(t(" \u{3000} "), None);
    let l = first_line(&[b(7, BlockKind::Text, "\nab\ncd")], &|_| vec![]).unwrap();
    assert_eq!((l.block, l.end), (BlockId(7), 3));
}

#[test]
fn markdown_being_typed_isnt_in_it() {
    for half in ["#", "# ", "###", "-", "- ", "*", "+ ", ">", "1.", "1) ", "[ ", "[ ] ", "[x]", "---", "```", "```rust", "**", "[["] {
        assert_eq!(t(half), None, "{half:?}");
    }
    for (typed, title) in [("# Plan", "Plan"), ("- Plan", "Plan"), ("1. Plan", "Plan"), ("[ ] Plan", "Plan"), ("- [ ] Plan", "Plan"), ("**Pl", "Pl"), ("a **bold** b", "a bold b"), ("~~no~~ `x`", "no x"), ("see [the book](https://a.b)", "see the book"), ("[[Rust]] notes", "Rust notes")] {
        assert_eq!(t(typed).as_deref(), Some(title), "{typed:?}");
    }
    // His own signs stay.
    for his in ["snake_case", "5 * 3 = 15", "#rust", "-5 degrees", "24. december", "C# or C++", "*.rs files", "a [b] c", "Why?", "1.5 litres"] {
        assert_eq!(t(his).as_deref(), Some(his));
    }
}

#[test]
fn it_is_cut_at_a_words_end() {
    let long = "Ownership is the set of rules that govern how a Rust program manages memory while it runs";
    assert_eq!(t(long).as_deref(), Some("Ownership is the set of rules that govern how a Rust program"));
    let sixty = format!("{} {}", "a".repeat(29), "b".repeat(30));
    assert_eq!(t(&format!("{sixty} c")), Some(sixty));
    assert_eq!(t(&"x".repeat(200)), Some("x".repeat(MAX)));
}

#[test]
fn emoji_and_chinese_stay_whole() {
    let family = "👨‍👩‍👧‍👦";
    assert_eq!(t(&family.repeat(70)), Some(family.repeat(MAX)));
    assert_eq!(t("🦀 Rust 🇳🇱").as_deref(), Some("🦀 Rust 🇳🇱"));
    assert_eq!(t("🎉").as_deref(), Some("🎉"));
    assert_eq!(t(&"学".repeat(80)), Some("学".repeat(MAX)));
    assert_eq!(t("学习 Rust").as_deref(), Some("学习 Rust"));
}

#[test]
fn a_menus_query_is_left_out() {
    let blocks = [b(1, BlockKind::Text, "Plan /hea"), b(2, BlockKind::Text, "next")];
    assert_eq!(first_line(&blocks, &|b| if b.id.0 == 1 { vec![5..9] } else { vec![] }).unwrap().title, "Plan");
    assert_eq!(first_line(&blocks, &|b| if b.id.0 == 1 { vec![0..9] } else { vec![] }).unwrap().title, "next");
    assert_eq!(first_line(&blocks, &|b| if b.id.0 == 1 { vec![5..99] } else { vec![] }).unwrap().title, "Plan /hea", "a range that isn't there");
}

/// The AI reads a title as words: a link it may not see, a locked note's
/// or no note's alike, is never in one.
#[test]
fn a_locked_notes_name_isnt_in_it() {
    let mut lib = Library::new();
    let locked = lib.create_note("Hidden diary", None).unwrap();
    lib.create_note("Rust", None).unwrap();
    let access = AiAccess::new(learning_skills_core::ai_access::Trust::EditsAllowed, [locked], []);
    let mut picked = b(1, BlockKind::Text, "See Hidden diary now");
    let url = learning_skills_core::links::NoteLink::note(lib.slug(locked).unwrap()).url();
    picked.text.update_marks(4..16, |m| m.link = Some(url.as_str().into()));
    assert_eq!(title_from(&lib, &access, std::slice::from_ref(&picked)).as_deref(), Some("See now"));
    let typed = |w: &str| title_from(&lib, &access, &[b(1, BlockKind::Text, w)]);
    assert_eq!(typed("See [[Hidden diary]] now").as_deref(), Some("See now"));
    assert_eq!(typed("See [[No such note]] now").as_deref(), Some("See now"), "as for one that isn't there");
    assert_eq!(typed("See [[Rust]] now").as_deref(), Some("See Rust now"));
    assert_eq!(typed("[[Hidden diary]]"), None);
    for nested in ["See [[ [[Hidden diary]] now", "See [[[Hidden diary]]] now", "See [[x\n[[Hidden diary]] now"] {
        let t = typed(nested).unwrap_or_default();
        assert!(t.starts_with("See") && !t.contains("diary"), "{nested:?}: {t:?}");
    }
    // Its lock can't be read: no link's words at all.
    assert_eq!(unseen_links(&lib, &|| None, &picked), [4..16]);
}
