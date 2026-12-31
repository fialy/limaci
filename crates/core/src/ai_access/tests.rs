use super::*;
use crate::format::markdown::{from_markdown, to_markdown};

/// A word only the locked note has, in its title and its body.
const SECRET: &str = "Zebrafish";

/// Piano › (Scales, Secret › Inner); Secret locked. Scales links to Secret
/// twice and to Piano once.
fn library() -> (Library, DocId, DocId, DocId, DocId) {
    let mut lib = Library::new();
    let piano = lib.add_for_tests("Piano", None);
    let scales = lib.add_for_tests("Scales", Some(piano));
    let secret = lib.add_for_tests(format!("{SECRET} diary"), Some(piano));
    let inner = lib.add_for_tests("Inner", Some(secret));
    lib.get_mut(secret).unwrap().blocks = from_markdown(&format!("The {SECRET} lives here."));
    let s = lib.slug(secret).unwrap().to_string();
    let p = lib.slug(piano).unwrap().to_string();
    let mut blocks = from_markdown(&format!("See [[{s}]] and [[{s}]], and [[{p}]].\n\nAgain: [[{s}#^ab12cd|my diary]]"));
    let title_of = |slug: &str| lib.id_for_slug(slug).and_then(|id| lib.get(id)).map(|d| d.title.text.clone());
    links::show_titles(&mut blocks, &title_of);
    lib.get_mut(scales).unwrap().blocks = blocks;
    (lib, piano, scales, secret, inner)
}

fn access(locked: &[DocId], hands_off: &[DocId], trust: Trust) -> AiAccess {
    AiAccess::new(trust, locked.iter().copied(), hands_off.iter().copied())
}

const ALL: [Trust; 3] = [Trust::ReadOnly, Trust::AskEach, Trust::EditsAllowed];

#[test]
fn a_delete_never_goes_ahead_without_asking() {
    let (_, _, scales, _, _) = library();
    for t in ALL {
        let d = access(&[], &[], t).check(Effect::Delete, &[scales]);
        assert!(matches!(d, Decision::Ask | Decision::Refuse(_)), "{t:?}: {d:?}");
    }
}

#[test]
fn edits_follow_the_trust_level() {
    let (_, _, scales, _, _) = library();
    assert_eq!(access(&[], &[], Trust::EditsAllowed).check(Effect::Edit, &[scales]), Decision::Allow);
    assert_eq!(access(&[], &[], Trust::AskEach).check(Effect::Edit, &[scales]), Decision::Ask);
    assert_eq!(access(&[], &[], Trust::ReadOnly).check(Effect::Edit, &[scales]), Decision::Refuse(Refusal::ReadOnly));
    for t in ALL {
        for e in [Effect::Read, Effect::Navigate, Effect::Show] {
            assert_eq!(access(&[], &[], t).check(e, &[scales]), Decision::Allow, "{t:?} {e:?}");
        }
    }
}

#[test]
fn hands_off_refuses_changes_but_not_reading() {
    let (_, piano, scales, _, _) = library();
    for t in ALL {
        let a = access(&[], &[scales], t);
        assert_eq!(a.check(Effect::Read, &[scales]), Decision::Allow);
        assert_eq!(a.check(Effect::Edit, &[scales]), Decision::Refuse(Refusal::HandsOff(scales)));
        assert_eq!(a.check(Effect::Delete, &[scales]), Decision::Refuse(Refusal::HandsOff(scales)));
        // A move of another note under it (the note and its new parent).
        assert_eq!(a.check(Effect::Edit, &[piano, scales]), Decision::Refuse(Refusal::HandsOff(scales)));
    }
}

#[test]
fn a_locked_note_is_no_such_note_for_everything() {
    let (_, piano, _, secret, _) = library();
    for t in ALL {
        let a = access(&[secret], &[], t);
        for e in [Effect::Read, Effect::Navigate, Effect::Show, Effect::Edit, Effect::Delete] {
            assert_eq!(a.check(e, &[secret]), Decision::Refuse(Refusal::NoSuchNote), "{t:?} {e:?}");
            assert_eq!(a.check(e, &[piano, secret]), Decision::Refuse(Refusal::NoSuchNote), "{t:?} {e:?}");
        }
        assert!(!a.visible(secret) && a.visible(piano));
    }
    // Locked wins over hands off: it must not say "hands-off".
    let a = access(&[secret], &[secret], Trust::EditsAllowed);
    assert_eq!(a.check(Effect::Edit, &[secret]), Decision::Refuse(Refusal::NoSuchNote));
}

#[test]
fn a_child_of_a_locked_note_has_no_parent_for_the_ai_and_a_new_one_starts_locked() {
    let (lib, piano, scales, secret, inner) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    assert_eq!(a.visible_parent(&lib, inner), None);
    assert_eq!(a.visible_parent(&lib, scales), Some(piano));
    assert!(a.child_starts_locked(Some(secret)));
    assert!(!a.child_starts_locked(Some(piano)));
    assert!(!a.child_starts_locked(None));
}

#[test]
fn lock_this_and_everything_under_it() {
    let (lib, piano, scales, secret, inner) = library();
    let mut all = with_descendants(&lib, piano);
    all.sort_by_key(|d| d.0);
    let mut want = vec![piano, scales, secret, inner];
    want.sort_by_key(|d| d.0);
    assert_eq!(all, want);
    assert_eq!(with_descendants(&lib, scales), vec![scales]);
    assert!(with_descendants(&lib, DocId(9999)).is_empty());
}

#[test]
fn links_to_a_locked_note_dont_show_its_title_or_slug() {
    let (lib, _, scales, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let md = to_markdown(lib.get(scales).unwrap());
    let slug = lib.slug(secret).unwrap();
    assert!(md.contains(SECRET) && md.contains(slug), "the test needs a leak to stop: {md}");
    let mut map = LockedLinks::default();
    let out = map.redact(&md, &|t| a.unseen(&lib, t));
    assert!(!out.contains(SECRET), "{out}");
    assert!(!out.contains(slug), "{out}");
    assert!(!out.contains("my diary"), "an alias to a locked note goes too: {out}");
    // One locked note, one number, whatever form its link takes: the
    // same link twice is `1`; another form of a link to it, `1-2`, so
    // writing back restores each form as it was.
    assert_eq!(out.matches("[[link not shown 1]]").count(), 2, "{out}");
    assert_eq!(out.matches("[[link not shown 1-2]]").count(), 1, "{out}");
    assert!(!out.contains("[[link not shown 2"), "{out}");
    // A link to a note that isn't locked stays.
    assert!(out.contains("Piano"), "{out}");
}

#[test]
fn a_link_written_as_the_locked_notes_title_goes_too() {
    let (lib, _, _, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let md = format!("Plain [[{SECRET} diary]] and an embed ![[{SECRET} diary]].");
    let out = LockedLinks::default().redact(&md, &|t| a.unseen(&lib, t));
    assert!(!out.contains(SECRET), "{out}");
    assert_eq!(out, "Plain [[link not shown 1]] and an embed ![[link not shown 1]].");
}

#[test]
fn writing_back_a_redacted_note_keeps_the_real_links() {
    let (lib, _, scales, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let md = to_markdown(lib.get(scales).unwrap());
    let mut map = LockedLinks::default();
    let shown = map.redact(&md, &|t| a.unseen(&lib, t));
    assert_eq!(map.restore(&shown).unwrap(), md);
    // The AI edits around a placeholder; the link comes back.
    let edited = shown.replace("See ", "Look at ");
    assert_eq!(map.restore(&edited).unwrap(), md.replace("See ", "Look at "));
}

#[test]
fn a_placeholder_the_chat_wasnt_shown_is_refused() {
    let (lib, _, scales, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let mut map = LockedLinks::default();
    map.redact(&to_markdown(lib.get(scales).unwrap()), &|t| a.unseen(&lib, t));
    for bad in ["[[link not shown 3]]", "[[link not shown 0]]", "[[link not shown x]]", "[[link not shown ]]", "[[link not shown 1-3]]", "[[link not shown 1-1]]", "[[link not shown 1-0]]", "[[link not shown 2]]", "[[link not shown 1-]]"] {
        assert!(map.restore(&format!("a {bad} b")).is_err(), "{bad}");
    }
    assert!(LockedLinks::default().restore("[[link not shown 1]]").is_err());
    // Text without placeholders goes through as it is.
    assert_eq!(map.restore("no links [[Piano]]").unwrap(), "no links [[Piano]]");
}

#[test]
fn trust_is_kept_by_key() {
    for t in ALL {
        assert_eq!(Trust::from_key(t.key()), Some(t));
    }
    assert_eq!(Trust::from_key("full"), None);
    assert_eq!(Trust::default(), Trust::EditsAllowed);
}

#[test]
fn the_text_the_ai_searches_doesnt_show_a_locked_notes_title() {
    let (lib, _, scales, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let doc = lib.get(scales).unwrap();
    let raw: String = doc.blocks.iter().map(|b| b.text.text.clone()).collect::<Vec<_>>().join(" ");
    assert!(raw.contains(SECRET), "the test needs a leak to stop: {raw}");
    let seen: String = doc.blocks.iter().map(|b| a.plain_text(&lib, &b.text)).collect::<Vec<_>>().join(" ");
    assert!(!seen.contains(SECRET) && !seen.contains("my diary"), "{seen}");
    assert!(seen.contains(UNSEEN_WORDS) && seen.contains("Piano"), "{seen}");
    // `[[…]]` written out as text, two different ones.
    let written = RichText::plain(format!("[[{SECRET} diary]] and [[{}#x]] and [[Piano]]", lib.slug(secret).unwrap()));
    assert_eq!(a.plain_text(&lib, &written), "a link not shown and a link not shown and [[Piano]]");
    // Nothing locked: the text as it is.
    assert_eq!(access(&[], &[], Trust::EditsAllowed).plain_text(&lib, &doc.blocks[0].text), doc.blocks[0].text.text);
}

/// Two locked notes: each its own number, its forms under it; and the
/// round trip gives back every form exactly.
#[test]
fn each_locked_note_keeps_one_number_across_its_link_forms() {
    let (mut lib, piano, _, secret, _) = library();
    let a = access(&[secret, piano], &[], Trust::EditsAllowed);
    let s = lib.slug(secret).unwrap().to_string();
    let p = lib.slug(piano).unwrap().to_string();
    let md = format!("[[{s}]] [[{p}|keys]] [[{s}|my diary]] [[{s}#Far]] [[{p}]] [[{s}]]");
    let mut map = LockedLinks::default();
    let out = map.redact(&md, &|t| a.unseen(&lib, t));
    assert_eq!(out, "[[link not shown 1]] [[link not shown 2]] [[link not shown 1-2]] [[link not shown 1-3]] [[link not shown 2-2]] [[link not shown 1]]");
    assert_eq!(map.restore(&out).unwrap(), md);
    let _ = &mut lib;
}

/// A note as the AI reads it: its Markdown, through `for_ai` and the
/// redactor, as every channel makes it.
fn ai_read(lib: &Library, a: &AiAccess, doc: &crate::Document, map: &mut LockedLinks) -> String {
    let shown = crate::Document { blocks: a.for_ai(lib, &doc.blocks, map), ..doc.clone() };
    map.redact(&to_markdown(&shown), &|t| a.unseen(lib, t))
}

/// A link to a locked note in a table cell, in a callout, and typed out
/// as `[[…]]` in plain text: none shows the locked note's title or slug,
/// and writing the Markdown back gives the same blocks (the callout aside:
/// Markdown never holds a callout's links, locked or not).
#[test]
fn a_locked_link_in_a_cell_a_callout_or_typed_out_is_hidden_and_written_back_whole() {
    use crate::{Block, BlockId, BlockKind, RichText};
    let (lib, _, _, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let s = lib.slug(secret).unwrap().to_string();
    let url = links::NoteLink::parse_target(&s).url();
    let mut doc = crate::Document::default();
    doc.blocks = from_markdown(&format!("| a | b |\n|---|---|\n| [[{s}|{SECRET} cell]] | x |\n\nPlain [[{SECRET} diary]] typed, and [[Nowhere at all]].\n"));
    // The typed one is text, not a link: as the editor stores it.
    let typed = doc.blocks.iter_mut().find(|b| b.text.text.contains("typed")).unwrap();
    typed.text = RichText::plain(format!("Plain [[{SECRET} diary]] typed, and [[Nowhere at all]]."));
    let mut c = Block::new(BlockId(77), BlockKind::Callout);
    c.text = RichText::plain(format!("{SECRET} diary"));
    let n = c.text.text.len();
    c.text.update_marks(0..n, |m| m.link = Some(url.clone()));
    doc.blocks.push(c);
    let before = doc.blocks.clone();
    let mut map = LockedLinks::default();
    let out = ai_read(&lib, &a, &doc, &mut map);
    assert!(!out.contains(SECRET), "{out}");
    assert!(!out.contains(&s), "{out}");
    // A typed link to no note reads as one to a locked note
    // (locked-slug-reads-as-missing.md), and is written back the same.
    assert!(!out.contains("Nowhere at all"), "a typed link to no note is not shown: {out}");
    assert_eq!(doc.blocks, before, "the note itself is never changed");
    // Written back as read: the cell and the typed text as they were.
    let back = from_markdown(&map.restore(&out).unwrap());
    let plain = |bs: &[Block]| bs.iter().filter(|b| !matches!(b.kind, BlockKind::Callout | BlockKind::Quote)).map(|b| (b.kind.clone(), b.text.clone())).collect::<Vec<_>>();
    let mut want = before.clone();
    want.retain(|b| !matches!(b.kind, BlockKind::Callout));
    assert_eq!(plain(&back), plain(&want), "{out}");
}


/// Typed out, a link to a locked note goes whatever it names it by (its
/// slug with an alias, its title), each target under its own number, so
/// nothing says the two are one note; a typed title of a note that isn't
/// locked stays as typed, and one of no note reads as a locked one.
#[test]
fn typed_links_go_by_the_note_they_name_and_others_stay() {
    use crate::{Block, BlockId, BlockKind, RichText};
    let (lib, _, _, secret, _) = library();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let s = lib.slug(secret).unwrap().to_string();
    let mut p = Block::new(BlockId(9), BlockKind::Text);
    p.text = RichText::plain(format!("[[{s}|the fish]] and [[{SECRET} diary]] and [[Piano]] and [[No such]]"));
    let mut cell_doc = crate::Document::default();
    cell_doc.blocks = from_markdown(&format!("| a |\n|---|\n| [[{s}|in a cell]] |\n"));
    let mut doc = crate::Document::default();
    doc.blocks = vec![p];
    doc.blocks.extend(cell_doc.blocks);
    let mut map = LockedLinks::default();
    let out = ai_read(&lib, &a, &doc, &mut map);
    for gone in [SECRET, "the fish", "in a cell", s.as_str()] {
        assert!(!out.contains(gone), "{gone}: {out}");
    }
    assert!(out.contains("[[link not shown 1]] and [[link not shown 2]] and"), "its slug and its title aren't said to be one: {out}");
    assert!(out.contains("[[link not shown 1-2]]"), "{out}");
    assert!(out.contains(r"\[\[Piano]] and [[link not shown 3]]"), "an open note's stays, no note's isn't shown: {out}");
    assert!(!out.contains("locked note 2"), "{out}");
    let back = from_markdown(&map.restore(&out).unwrap());
    assert_eq!(back.iter().map(|b| b.text.clone()).collect::<Vec<_>>(), doc.blocks.iter().map(|b| b.text.clone()).collect::<Vec<_>>());
    assert_eq!(back[1].kind, doc.blocks[1].kind, "the cell's link comes back");
}

// A locked note reads the same as no note (locked-slug-reads-as-missing.md).

/// "Open" (seen), a locked note under the old slug `1a2` titled "Hidden
/// Title", and nothing under `9z9` or "Nothing Here".
fn guessed() -> (Library, AiAccess, DocId) {
    let mut lib = Library::new();
    let open = lib.add_for_tests("Open", None);
    let locked = lib.add_with_slug("Hidden Title", None, "1a2").unwrap();
    (lib, access(&[locked], &[], Trust::EditsAllowed), open)
}

/// `md` as a note's text, as the AI reads it.
fn read(lib: &Library, a: &AiAccess, md: &str) -> (String, LockedLinks) {
    let doc = crate::Document { blocks: from_markdown(md), ..Default::default() };
    let mut map = LockedLinks::default();
    let out = ai_read(lib, a, &doc, &mut map);
    (out, map)
}

/// Everything the AI reads of a note is the same, numbers too, with a
/// locked note there and with it removed: its title is a visible note's
/// (whatever the case), a file's name, or no other's, and its old slug a
/// visible note's title.
#[test]
fn a_locked_note_there_or_removed_reads_the_same() {
    let make = || {
        let mut lib = Library::new();
        lib.add_for_tests("Plan", None);
        lib.add_for_tests("1a2", None);
        // Made last, where a title is looked up first.
        let locked: Vec<DocId> = [("PLAN", "1a2"), ("Secret", "s1"), ("scan.png", "s2")].iter().map(|(t, s)| lib.add_with_slug(*t, None, *s).unwrap()).collect();
        let under = lib.add_with_slug("Plan", Some(locked[1]), "s3").unwrap();
        (lib, [locked, vec![under]].concat())
    };
    let (with, locked) = make();
    let (mut without, _) = make();
    locked.iter().for_each(|&id| without.remove(id));
    let a = access(&locked, &[], Trust::EditsAllowed);
    let md = "[[Plan]] [[plan|words]] [[ PLAN #Part]] [[1a2]] [[s1]] [[Secret]] [[secret|it]] [[s1|it]] [[s3]] [[scan.png]] [[s2]] [[None]]";
    let (one, map) = read(&with, &a, md);
    assert_eq!(one, read(&without, &a, md).0);
    for shown in ["words", "[[1a2", "[[scan.png"] {
        assert!(one.contains(shown), "{shown}: {one}");
    }
    for gone in ["Secret", "s1", "s2", "s3", "None"] {
        assert!(!one.contains(gone), "{gone}: {one}");
    }
    assert_eq!(from_markdown(&map.restore(&one).unwrap())[0].text, from_markdown(md)[0].text, "written back as it was");
    for t in [RichText::plain(md), from_markdown(md).remove(0).text] {
        assert_eq!(a.plain_text(&with, &t), a.plain_text(&without, &t));
        let (from, to) = (3, t.text.len() - 4);
        assert_eq!(a.plain_text_in(&with, &t, from..to), a.plain_text_in(&without, &t, from..to));
    }
    // The app's own reading of the link is as it was: any note counts.
    assert_eq!(links::resolve(&with, "secret"), Some(locked[1]));
}

/// With nothing locked, the AI's lookup answers as the app's own does
/// (`links::resolve`), whatever the target: the two mustn't drift.
#[test]
fn with_nothing_locked_a_target_means_what_it_does_in_the_app() {
    let mut lib = Library::new();
    let a = lib.create_note("Biology", None).unwrap();
    let b = lib.create_note("Chemistry", None).unwrap();
    let cells = lib.create_note("Cells", Some(a)).unwrap();
    lib.create_note("cells", Some(b)).unwrap();
    lib.create_note("CELLS", Some(cells)).unwrap();
    lib.create_note("Biology", Some(b)).unwrap();
    let slug = lib.slug(cells).unwrap().to_string();
    lib.create_note(&slug, Some(a)).unwrap();
    lib.create_note("", None).unwrap();
    lib.create_note("  Spaced  ", Some(b)).unwrap();
    let open = access(&[], &[], Trust::EditsAllowed);
    let mut targets: Vec<String> = ["", "  ", "untitled", "Untitled", "nothing", "Spaced", "  spaced  "].map(String::from).to_vec();
    let mut stack: Vec<DocId> = lib.roots().to_vec();
    while let Some(id) = stack.pop() {
        stack.extend(lib.children(id).iter().copied());
        let t = links::shown_title(&lib.get(id).unwrap().title.text);
        targets.extend([t.to_uppercase(), format!(" {t} "), t, lib.slug(id).unwrap().to_string()]);
    }
    for t in &targets {
        assert_eq!(open.visible_target(&lib, t), links::resolve(&lib, t), "{t:?}");
    }
}

/// The two read back alike, with each its own number: link marks, typed
/// text, embeds, headings and titles.
#[test]
fn a_locked_link_and_a_missing_one_read_alike() {
    let (lib, a, _) = guessed();
    for (locked, missing) in [
        ("[[1a2]]", "[[9z9]]"),
        ("[[1a2#Part]]", "[[9z9#Part]]"),
        ("[[1a2|words]]", "[[9z9|words]]"),
        ("[[Hidden Title]]", "[[Nothing Here]]"),
        ("![[1a2]]", "![[9z9]]"),
    ] {
        let (one, _) = read(&lib, &a, &format!("Before {locked} after."));
        let (two, _) = read(&lib, &a, &format!("Before {missing} after."));
        assert_eq!(one, two, "{locked} / {missing}");
        assert!(one.contains("[[link not shown 1]]"), "{one}");
    }
    // In one note: each its own number, the same target the same one.
    let (both, _) = read(&lib, &a, "[[1a2]] [[9z9]] [[9z9]] [[NINE]] [[nine]]");
    assert_eq!(both.trim(), "[[link not shown 1]] [[link not shown 2]] [[link not shown 2]] [[link not shown 3]] [[link not shown 3-2]]");
}

#[test]
fn plain_text_reads_both_alike() {
    let (lib, a, _) = guessed();
    let marked = |md: &str| from_markdown(md).remove(0).text;
    for t in [marked("x [[1a2]] y"), RichText::plain("x [[1a2]] y")] {
        assert_eq!(a.plain_text(&lib, &t), "x a link not shown y");
    }
    for t in [marked("x [[9z9]] y"), RichText::plain("x [[9z9]] y")] {
        assert_eq!(a.plain_text(&lib, &t), "x a link not shown y");
        assert_eq!(a.plain_text_in(&lib, &t, 0..5), "x a link not shown");
    }
}

/// A placeholder for a missing target is written back as the AI saw it;
/// one from before the words changed is refused; a seen note stays a link
/// with its title; a file's name is no note and stays.
#[test]
fn restore_gives_back_a_missing_target_and_refuses_the_old_words() {
    let (lib, a, _) = guessed();
    let (out, map) = read(&lib, &a, "See [[9z9|the nine]] and [[Open]] and ![[photo.png]].");
    assert!(out.contains("[[link not shown 1]]") && out.contains("Open") && out.contains("photo.png"), "{out}");
    let back = map.restore(&out).unwrap();
    assert!(back.contains("[[9z9|the nine]]"), "{back}");
    assert!(map.restore("x [[locked note 1]]").is_err());
    assert!(map.restore("x [[link not shown 7]]").is_err());
}

/// A reply he puts into a note: a placeholder is plain words
/// (insert-selection-into-note.md, 10); other links stay.
#[test]
fn placeholders_become_plain_words() {
    assert_eq!(
        placeholders_as_words("see [[link not shown 1]], ![[link not shown 2]] and [[other]]"),
        "see a link not shown, a link not shown and [[other]]"
    );
    assert_eq!(placeholders_as_words("no links"), "no links");
}

// ---- A link not shown never comes back as words ----

/// A visible note with a link to the locked "Zebrafish diary" (slug
/// "s1"): picked (a link mark) and typed out.
fn planted() -> (Library, AiAccess, crate::Document) {
    use crate::{Block, BlockId, BlockKind};
    let mut lib = Library::new();
    lib.add_for_tests("Open", None);
    let secret = lib.add_with_slug(format!("{SECRET} diary"), None, "s1").unwrap();
    let mut doc = crate::Document { blocks: from_markdown(&format!("Picked [[s1|{SECRET} diary]].")), ..Default::default() };
    let mut typed = Block::new(BlockId(50), BlockKind::Text);
    typed.text = RichText::plain(format!("Typed [[{SECRET} diary]]."));
    doc.blocks.push(typed);
    (lib, access(&[secret], &[], Trust::EditsAllowed), doc)
}

/// The placeholders in `md`, brackets and all.
fn placeholders(md: &str) -> Vec<String> {
    wiki_spans(md).into_iter().filter(|(_, i)| i.starts_with(PLACEHOLDER)).map(|(r, _)| md[r].to_string()).collect()
}

/// What the AI reads after it wrote `md`; `None`: the write was refused.
fn wrote(lib: &Library, a: &AiAccess, map: &mut LockedLinks, md: &str) -> Option<String> {
    let blocks = from_markdown(&a.restore(lib, map, md).ok()?);
    Some(a.body_for_ai(lib, &crate::Document { blocks, ..Default::default() }, map))
}

/// The AI puts either placeholder anywhere it can: it reads back as not
/// shown, or the write is refused. In plain text it's never refused.
#[test]
fn a_placeholder_put_anywhere_never_reads_back_as_words() {
    let (lib, a, doc) = planted();
    let mut map = LockedLinks::default();
    let read = a.body_for_ai(&lib, &doc, &mut map);
    let both = placeholders(&read);
    assert_eq!(both.len(), 2, "{read}");
    for p in &both {
        for (md, fine) in [
            (format!("Plain {p} and **bold {p}** and *{p}*."), true),
            (format!("# Heading {p}\n\n- item {p}\n- [ ] to do {p}\n\n> quoted {p}"), true),
            (format!("| a |\n|---|\n| {p} |"), true),
            (format!("[x {p}](http://a.b)"), false),
            (format!("[{p}](http://a.b)"), false),
            (format!("[[a{p}"), false),
            (format!("[[a [[b {p}"), false),
            (format!("[{p}"), false),
            (format!("[{p}]"), false),
            (format!("`{p}`"), false),
            (format!("`[[` {p}"), false),
            (format!("```\n{p}\n```"), false),
            (format!("![x {p}](p.png)"), false),
            (format!("![{p}](p.png)"), false),
            (format!("!{p}"), false),
            (format!("<b>{p}</b>\n\n<div>\n{p}\n</div>"), false),
            (format!("| a |\n|---|\n| [x {p}](http://a.b) |"), false),
            // Nothing it writes beside it makes up for the one that shows.
            (format!("`{p}` [[nowhere]] [[nor here]]"), false),
            (format!("`{p}` {p}"), false),
            (format!(r"`{p}` `\[\[link not shown 1\]\]` `\[\[link not shown 2\]\]`"), false),
            (format!(r"`{p}` ![\[\[link not shown 1\]\] \[\[link not shown 2\]\]](p.png)"), false),
            (format!("[a]: http://a.b '{p}'\n\n[a]"), false),
            (format!("{p}{p} {p}"), true),
            (format!("{}{}", both[0], both[1]), true),
        ] {
            let back = wrote(&lib, &a, &mut map, &md);
            assert!(back.is_some() || !fine, "refused: {md}");
            for word in [SECRET, "diary", "s1"] {
                assert!(!back.as_deref().unwrap_or_default().contains(word), "{word} shows after {md}: {back:?}");
            }
        }
    }
}

/// A web link that already has a typed `[[…]]` in its words: hidden, and
/// written back as read it is saved as it was, other marks too.
#[test]
fn a_typed_link_inside_a_web_links_words_is_hidden_and_kept() {
    use crate::{Block, BlockId, BlockKind};
    let (lib, a, _) = planted();
    for words in [format!("see [[{SECRET} diary]] here"), format!("[[{SECRET} diary]]"), format!("[[s1|{SECRET}]] and [[Nowhere]]")] {
        let mut b = Block::new(BlockId(1), BlockKind::Text);
        b.text = RichText::plain(format!("Go: {words} now "));
        b.text.update_marks(4..4 + words.len(), |m| m.link = Some("http://a.b".into()));
        b.text.push("and on", crate::Marks { link: Some("http://a.b".into()), bold: true, ..Default::default() });
        let doc = crate::Document { blocks: vec![b.clone()], ..Default::default() };
        let mut map = LockedLinks::default();
        let read = a.body_for_ai(&lib, &doc, &mut map);
        for gone in [SECRET, "s1", "Nowhere"] {
            assert!(!read.contains(gone), "{gone}: {read}");
        }
        assert!(read.contains("http://a.b") && !placeholders(&read).is_empty(), "{read}");
        let back = from_markdown(&a.restore(&lib, &map, &read).unwrap());
        assert_eq!(back[0].text, b.text, "{read}");
    }
}

/// Written back as read, these are saved as they were: code with `[[…]]`
/// in it, a matrix, and two links side by side.
#[test]
fn what_was_read_is_written_back_the_same() {
    let (lib, a, _) = planted();
    for md in [
        "```python\nx = [[[1]]]\ny = [[1]]\nz = [[1, 2], [3, 4]]\n```",
        "```sh\nif [[ -f x ]]; then echo [[ y ]]; fi\n```",
        "In a line: `[[1]]` and `[[[1]]]`.",
        "[[s1|Zebrafish diary]][[Nowhere]] and [[s1#Part|there]]",
        "| a | b |\n|---|---|\n| [[s1\\|Zebrafish diary]] | x |",
    ] {
        let doc = crate::Document { blocks: from_markdown(md), ..Default::default() };
        let mut map = LockedLinks::default();
        let read = a.body_for_ai(&lib, &doc, &mut map);
        assert!(!read.contains(SECRET) && !read.contains("s1"), "{read}");
        let back = from_markdown(&a.restore(&lib, &map, &read).unwrap_or_else(|e| panic!("{e}: {read}")));
        assert_eq!(back, doc.blocks, "{read}");
    }
}

/// A paragraph with a picked link turned into code keeps its link mark:
/// hidden, and still hidden after it's written back as read, or put
/// anywhere else.
#[test]
fn a_picked_link_in_a_code_block_never_reads_back_as_words() {
    let (lib, a, mut doc) = planted();
    doc.blocks.truncate(1);
    doc.blocks[0].kind = crate::BlockKind::Code { lang: None };
    let mut map = LockedLinks::default();
    let read = a.body_for_ai(&lib, &doc, &mut map);
    let p = placeholders(&read).remove(0);
    for md in [read.clone(), p.clone(), format!("`{p}`")] {
        let back = wrote(&lib, &a, &mut map, &md).expect("taken");
        assert!(!back.contains(SECRET) && !back.contains("s1") && back.contains(&p), "{back}");
    }
}

/// A locked note's title with brackets, as a picked link: it stays a link
/// when it's written back (its words with round brackets, as a `]` always
/// was), and its words never show.
#[test]
fn a_title_with_brackets_stays_a_link() {
    let mut lib = Library::new();
    let secret = lib.add_with_slug(format!("[{SECRET}] plan"), None, "s1").unwrap();
    let a = access(&[secret], &[], Trust::EditsAllowed);
    let mut doc = crate::Document { blocks: from_markdown("Go to x"), ..Default::default() };
    let mut link = RichText::plain("Go to ");
    link.push(&format!("[{SECRET}] plan"), crate::Marks { link: Some(links::NoteLink::parse_target("s1").url()), ..Default::default() });
    doc.blocks[0].text = link;
    let mut map = LockedLinks::default();
    let read = a.body_for_ai(&lib, &doc, &mut map);
    assert_eq!(read.trim(), "Go to [[link not shown 1]]");
    let back = from_markdown(&a.restore(&lib, &map, &read).unwrap());
    let (_, m) = back[0].text.spans().last().unwrap();
    assert_eq!(m.link, Some(links::NoteLink::parse_target("s1").url()));
    assert_eq!(back[0].text.text, format!("Go to ({SECRET}) plan"));
}

/// A placeholder for a note opened to the AI since is put back wherever
/// the AI has it: there's nothing left to hide.
#[test]
fn a_link_to_a_note_opened_since_goes_anywhere() {
    let (lib, a, doc) = planted();
    let mut map = LockedLinks::default();
    let p = placeholders(&a.body_for_ai(&lib, &doc, &mut map)).remove(1);
    let open = access(&[], &[], Trust::EditsAllowed);
    assert!(a.restore(&lib, &map, &format!("`{p}`")).is_err());
    assert!(open.restore(&lib, &map, &format!("`{p}`")).is_ok());
}

/// A callout's link to a locked note is put back as a link, never as the
/// bare words it showed: where the callout was (a rewrite makes it a
/// quote, as before), or anywhere else.
#[test]
fn a_callouts_placeholder_is_put_back_as_a_link() {
    use crate::{Block, BlockId, BlockKind};
    let (lib, a, _) = planted();
    let mut c = Block::new(BlockId(1), BlockKind::Callout);
    c.text = RichText::plain(format!("See {SECRET} diary"));
    let n = c.text.text.len();
    let url = links::NoteLink::parse_target("s1").url();
    c.text.update_marks(4..n, |m| m.link = Some(url.clone()));
    let mut map = LockedLinks::default();
    let read = a.body_for_ai(&lib, &crate::Document { blocks: vec![c], ..Default::default() }, &mut map);
    let p = placeholders(&read).remove(0);
    for md in [read.clone(), p.clone(), format!("- item {p}")] {
        let blocks = from_markdown(&a.restore(&lib, &map, &md).expect("taken"));
        let linked: String = blocks.iter().flat_map(|b| b.text.spans().filter(|(_, m)| m.link.as_ref() == Some(&url)).map(|(r, _)| b.text.text[r].to_string())).collect();
        assert_eq!(linked, format!("{SECRET} diary"), "a link, its words kept: {blocks:?}");
        let back = a.body_for_ai(&lib, &crate::Document { blocks, ..Default::default() }, &mut map);
        assert!(!back.contains(SECRET) && back.contains("[[link not shown 1]]"), "{back}");
    }
}
