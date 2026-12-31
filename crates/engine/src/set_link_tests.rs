//! The phone's link box (`BlockEdit::set_link`): a link put on a
//! selection, typed in as new words, changed or taken off, through the
//! gate a typed link goes through, with no limit on an ordinary address.

use super::*;
use crate::Engine;
use crate::blocks_tests::engine;

/// A note of the one block `md`, open for editing.
fn open(e: &Engine, md: &str) -> (String, BlockEdit) {
    let uid = e.create_note(None, "SYNC TEST link box".into()).unwrap();
    e.set_markdown(uid.clone(), format!("{md}\n")).unwrap();
    let id = e.note(uid.clone()).unwrap().blocks[0].id;
    let x = e.open_block_edit(uid.clone(), id).unwrap();
    (uid, x)
}

/// The note's Markdown once the edit is saved.
fn saved(e: &Engine, uid: &str, x: &mut BlockEdit) -> String {
    e.save_block_edit(x).unwrap();
    e.markdown(uid.into()).unwrap().trim().to_string()
}

#[test]
fn a_selection_becomes_a_link_and_keeps_its_marks_and_selection() {
    let e = engine("set-link-selection");
    let (uid, mut x) = open(&e, "- see **the site** now");
    x.select(4, 12);
    assert!(x.set_link(4, 12, None, Some(" https://a.org/x ")));
    assert_eq!(x.caret(), (4, 12), "the selection stays");
    assert_eq!(x.text(), "see the site now");
    let r = &x.runs()[1];
    assert_eq!((r.text.as_str(), r.bold, r.link.as_deref()), ("the site", true, Some("https://a.org/x")));
    let md = saved(&e, &uid, &mut x);
    let (again, y) = open(&e, &md);
    assert_eq!(y.runs(), x.runs(), "{md} reads back as it ({again})");
}

#[test]
fn a_new_links_words_go_in_at_the_caret_and_typing_after_it_is_plain() {
    let e = engine("set-link-new");
    let (uid, mut x) = open(&e, "a  b");
    x.select(2, 2);
    assert!(x.set_link(2, 2, Some("👍 site"), Some("https://a.org")));
    assert_eq!(x.caret(), (9, 9));
    x.replace(9, 9, "!");
    assert_eq!(saved(&e, &uid, &mut x), "a [👍 site](https://a.org)! b");
}

/// The typed form stops at 200 characters for the words and the address
/// together; an ordinary shared address is often longer than that.
#[test]
fn a_long_address_and_one_with_brackets_are_links() {
    let e = engine("set-link-long");
    let long = format!("https://example.com/maps?q={}", "a".repeat(900));
    for target in [long.as_str(), "https://en.wikipedia.org/wiki/Set_(mathematics)", "mailto:a@b.org", "tel:+31201234567"] {
        let (uid, mut x) = open(&e, "words");
        assert!(x.set_link(0, 5, None, Some(target)), "{target}");
        let md = saved(&e, &uid, &mut x);
        let (_, y) = open(&e, &md);
        assert_eq!(y.runs(), x.runs(), "{md}");
        assert_eq!(y.runs()[0].link.as_deref(), Some(target));
    }
}

/// Refused: the words, the marks, the caret and the undo steps as before.
#[test]
fn a_refused_address_changes_nothing() {
    let e = engine("set-link-refused");
    for target in ["javascript:alert(1)", " JaVaScript:x", "java\tscript:x", "vbscript:x", "data:text/html,hi", "file:///etc/passwd", "", "  ", "note:", "https://a.org/<b>\nc"] {
        let (uid, mut x) = open(&e, "a **b** [c](https://c.org)");
        x.select(1, 3);
        let (runs, steps) = (x.runs(), x.core.can_undo());
        assert!(!x.set_link(1, 3, None, Some(target)), "{target:?}");
        assert!(!x.set_link(3, 3, Some("new"), Some(target)), "{target:?}");
        assert!(!x.set_link(4, 5, None, Some(target)), "{target:?} over a link");
        assert_eq!((x.runs(), x.caret(), x.core.can_undo()), (runs, (1, 3), steps), "{target:?}");
        assert_eq!(saved(&e, &uid, &mut x), "a **b** [c](https://c.org)");
    }
}

#[test]
fn nothing_to_link_is_refused() {
    let e = engine("set-link-nothing");
    let (_, mut x) = open(&e, "ab");
    assert!(!x.set_link(1, 1, None, Some("https://a.org")), "no words");
    assert!(!x.set_link(1, 1, Some(" "), Some("https://a.org")), "blank words");
    assert!(!x.set_link(1, 1, Some("a\nb"), Some("https://a.org")), "two lines");
    assert_eq!(x.text(), "ab");
    let (_, mut x) = open(&e, "a b");
    assert!(!x.set_link(1, 2, None, Some("https://a.org")), "a space selected");
}

/// `Hi![x](…)` is a picture in Markdown, so the link would be lost there.
#[test]
fn a_link_right_after_an_exclamation_mark_is_refused() {
    let e = engine("set-link-picture");
    let (uid, mut x) = open(&e, "Hi! x");
    assert!(!x.set_link(3, 3, Some("site"), Some("https://a.org")));
    assert!(!x.set_link(3, 5, None, Some("https://a.org")));
    assert!(x.set_link(4, 5, None, Some("https://a.org")));
    assert_eq!(saved(&e, &uid, &mut x), "Hi! [x](https://a.org)");
}

#[test]
fn a_link_is_changed_and_taken_off_with_its_words_kept() {
    let e = engine("set-link-change");
    let (uid, mut x) = open(&e, "a [b **c**](https://old.org) d");
    x.select(3, 3);
    assert!(x.set_link(2, 5, None, Some("https://new.org")));
    assert_eq!(x.caret(), (3, 3), "the caret stays");
    assert_eq!(saved(&e, &uid, &mut x), "a [b **c**](https://new.org) d");
    assert!(x.set_link(2, 5, None, None));
    assert_eq!(saved(&e, &uid, &mut x), "a b **c** d");
}

/// A link on spaces alone (the Mac can make one) still comes off.
#[test]
fn a_link_on_spaces_is_taken_off() {
    let e = engine("set-link-spaces");
    let (_, mut x) = open(&e, "a b");
    x.core.doc.blocks[0].text.update_marks(1..2, |m| m.link = Some("https://a.org".into()));
    assert!(x.set_link(1, 2, None, None));
    assert!(x.runs().iter().all(|r| r.link.is_none()));
}

/// Each is one step back, apart from the typing before it.
#[test]
fn setting_a_link_is_one_undo_step() {
    let e = engine("set-link-undo");
    let (_, mut x) = open(&e, "a");
    x.replace(1, 1, " b");
    x.set_link(3, 3, Some("c"), Some("https://c.org"));
    x.replace(4, 4, "d");
    assert!(x.core.undo());
    assert_eq!((x.text(), x.runs().len()), ("a bc".into(), 2), "the typing after it");
    assert!(x.core.undo());
    assert_eq!(x.text(), "a b", "the link");
    assert!(x.core.undo());
    assert_eq!(x.text(), "a");
}
