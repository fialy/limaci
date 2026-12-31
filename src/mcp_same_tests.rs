//! The AI writes a whole note back: what it left as it was stays whole,
//! also what Markdown can't hold (a file, a table's widths and header
//! setting). What it removed or changed is removed or changed.

use super::{Ctx, apply};
use learning_skills_core::{Align, Block, BlockId, BlockKind, DocId, Library, Marks, RichText, Table, TableCell};
use learning_skills_engine::normalized;
use serde_json::{Value, json};

fn text(id: u64, s: &str) -> Block {
    Block { text: RichText::plain(s), ..Block::new(BlockId(id), BlockKind::Text) }
}

fn file(id: u64, name: &str, path: &str) -> Block {
    Block::new(BlockId(id), BlockKind::File { path: path.into(), name: name.into() })
}

/// No header row, and columns dragged to a width.
fn table(id: u64, rows: &[&[&str]], widths: &[f32]) -> Block {
    let rows: Vec<Vec<TableCell>> = rows.iter().map(|r| r.iter().map(|s| TableCell::new(RichText::plain(*s))).collect()).collect();
    Block::new(BlockId(id), BlockKind::Table(Table { col_aligns: vec![Align::Left; widths.len()], rows, header: false, widths: Some(widths.to_vec()) }))
}

fn prices(id: u64) -> Block {
    table(id, &[&["Bakery", "12"], &["Books", "30"]], &[210., 90.])
}

fn run(lib: &mut Library, tool: &str, args: Value) -> String {
    let assets = std::env::temp_dir().join("lsk-ai-same-none");
    apply(lib, &Ctx { assets: &assets, web_ok: false }, &Default::default(), tool, &args).map(|p| super::text_only(&p)).unwrap()
}

/// A note of `blocks`, and what the AI reads of it.
fn note(blocks: &[Block]) -> (Library, DocId, String) {
    let mut lib = Library::new();
    let id = lib.create_note("Note", None).unwrap();
    lib.get_mut(id).unwrap().blocks = blocks.to_vec();
    let read: Value = serde_json::from_str(&run(&mut lib, "read_note", json!({ "id_or_slug": id.0.to_string() }))).unwrap();
    (lib, id, read["markdown"].as_str().unwrap().to_string())
}

/// `blocks`, after the AI wrote back what `edit` makes of what it read.
fn rewritten(blocks: &[Block], edit: impl FnOnce(String) -> String) -> Vec<Block> {
    let (mut lib, id, md) = note(blocks);
    let new = edit(md.clone());
    run(&mut lib, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": new }));
    let out = lib.get(id).unwrap().blocks.clone();
    let mut ids: Vec<u64> = out.iter().map(|b| b.id.0).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), out.len(), "no id twice: {md}");
    out
}

fn ids(blocks: &[Block]) -> Vec<u64> {
    blocks.iter().map(|b| b.id.0).collect()
}

fn table_of(b: &Block) -> &Table {
    let BlockKind::Table(t) = &b.kind else { panic!("{b:?}") };
    t
}

#[track_caller]
fn all_kept(got: &[Block], want: &[Block]) {
    assert_eq!(ids(got), ids(want));
    assert_eq!(normalized(got), normalized(want));
}

#[test]
fn files_and_tables_left_as_they_were_stay_whole() {
    for (name, path) in [("Plan.pdf", "files/plan.pdf"), ("My plan (2).pdf", "/Users/me/My plans/plan (2).pdf"), ("a_b*c.txt", "a_b_c.txt")] {
        let was = [text(1, "one"), file(2, name, path), text(3, "two"), prices(4), text(5, "three")];
        all_kept(&rewritten(&was, |md| md), &was);
        // With the text around them rewritten.
        let got = rewritten(&was, |md| md.replace("one", "First, one").replace("two", "Then two\n\nand more"));
        assert_eq!(ids(&got)[..3], [1, 2, 3], "{name}");
        let (f, t) = (got.iter().find(|b| b.id.0 == 2).unwrap(), got.iter().find(|b| b.id.0 == 4).unwrap());
        assert_eq!((&f.kind, &t.kind), (&was[1].kind, &was[3].kind), "{name}");
    }
}

#[test]
fn moved_they_stay_whole() {
    let was = [file(1, "Plan.pdf", "files/plan.pdf"), text(2, "one"), prices(3), text(4, "two")];
    let got = rewritten(&was, |md| {
        let mut parts: Vec<&str> = md.trim().split("\n\n").collect();
        parts.reverse();
        parts.join("\n\n")
    });
    let kinds: Vec<_> = got.iter().map(|b| b.kind.clone()).collect();
    assert_eq!(kinds, [BlockKind::Text, was[2].kind.clone(), BlockKind::Text, was[0].kind.clone()]);
    assert_eq!((got[1].id.0, got[3].id.0), (3, 1));
}

#[test]
fn what_the_ai_changed_is_changed() {
    let was = [file(1, "Plan.pdf", "files/plan.pdf"), prices(2)];
    let got = rewritten(&was, |md| md.replace("[Plan.pdf]", "[The new plan]").replace("30", "35").replace("| Books", "| Pens | 4 |\n| Books"));
    assert_eq!(ids(&got), [1, 2]);
    assert_eq!(got[0].kind, BlockKind::File { path: "files/plan.pdf".into(), name: "The new plan".into() });
    assert!(got[0].text.is_empty());
    let want = table(2, &[&["Bakery", "12"], &["Pens", "4"], &["Books", "35"]], &[210., 90.]);
    assert_eq!(got[1].kind, want.kind);
}

/// Every cell in other words (a translation): the same table, by its place.
#[test]
fn a_table_in_other_words_keeps_its_looks() {
    let was = [text(1, "one"), prices(2)];
    let got = rewritten(&was, |md| md.replace("Bakery", "Bäckerei").replace("Books", "Bücher").replace("12", "13").replace("30", "31"));
    assert_eq!(got[1].kind, table(2, &[&["Bäckerei", "13"], &["Bücher", "31"]], &[210., 90.]).kind);
}

/// Columns keep their own widths, whatever is put between or taken out.
#[test]
fn columns_put_in_or_taken_out() {
    let was = [prices(1)];
    let wider = rewritten(&was, |_| "| Bakery | new | 12 |\n| --- | --- | --- |\n| Books | x | 30 |".into());
    let t = table_of(&wider[0]);
    assert_eq!((t.header, t.widths.clone()), (false, Some(vec![210., 150., 90.])));
    let one = rewritten(&was, |_| "| 12 |\n| --- |\n| 30 |".into());
    assert_eq!(table_of(&one[0]).widths, Some(vec![90.]));
}

/// A row above the first one, in a table that had no header, is its header.
#[test]
fn a_header_the_ai_adds_is_one() {
    let got = rewritten(&[prices(1)], |_| "| Shop | Price |\n| --- | --- |\n| Bakery | 12 |\n| Books | 30 |".into());
    let t = table_of(&got[0]);
    assert_eq!((t.header, t.rows.len(), t.widths.clone()), (true, 3, Some(vec![210., 90.])));
}

/// Only a new row is one: not rows swapped, nor a row that comes twice.
#[test]
fn a_table_without_a_header_gets_none_by_other_changes() {
    let swapped = rewritten(&[prices(1)], |_| "| Books | 30 |\n| --- | --- |\n| Bakery | 12 |".into());
    assert!(!table_of(&swapped[0]).header);
    let and_edited = rewritten(&[prices(1)], |_| "| Books | 35 |\n| --- | --- |\n| Bakery | 12 |".into());
    assert!(!table_of(&and_edited[0]).header);
    let twice = table(1, &[&["a", "b"], &["c", "d"], &["a", "b"]], &[80., 80.]);
    assert!(!table_of(&rewritten(std::slice::from_ref(&twice), |md| md.replace('d', "e"))[0]).header);
    assert!(!table_of(&rewritten(&[twice], |md| md.replacen('a', "z", 1))[0]).header);
}

/// A changed table's cells keep its own ids, also where another table was.
#[test]
fn cell_ids_are_the_tables_own() {
    let with_ids = |mut b: Block, from: u64| {
        if let BlockKind::Table(t) = &mut b.kind {
            t.rows.iter_mut().flatten().zip(from..).for_each(|(c, id)| c.id = BlockId(id));
        }
        b
    };
    let was = [with_ids(prices(1), 100), text(2, "and"), with_ids(table(3, &[&["Ada", "London"], &["Alan", "Bletchley"]], &[70., 300.]), 200)];
    let got = rewritten(&was, |_| "| Ada | London |\n| --- | --- |\n| Alan | Manchester |\n\nand\n\n| Bakery | 12 |\n| --- | --- |\n| Books | 30 |".into());
    let cells = |b: &Block| table_of(b).rows.iter().flatten().map(|c| c.id.0).collect::<Vec<_>>();
    assert_eq!((cells(&got[0]), cells(&got[2])), (vec![200, 201, 202, 203], vec![100, 101, 102, 103]));
}

/// A quote's lines under it: whole when left, gone when taken out.
#[test]
fn a_line_taken_out_of_a_quote_is_gone() {
    let mut quote = Block { text: RichText::plain("first"), ..Block::new(BlockId(1), BlockKind::Quote) };
    quote.children = vec![text(11, "second")];
    let was = [quote, text(2, "end")];
    all_kept(&rewritten(&was, |md| md), &was);
    let got = rewritten(&was, |md| {
        assert!(md.contains("> second"), "{md}");
        md.replace("> second", "")
    });
    assert_eq!((got[0].text.text.as_str(), got[0].children.len()), ("first", 0));
}

#[test]
fn what_the_ai_took_out_is_gone() {
    let was = [text(1, "one"), file(2, "Plan.pdf", "files/plan.pdf"), prices(3), text(4, "two")];
    let got = rewritten(&was, |_| "one\n\nquite other words\n\n| Name | Born | Where |\n| --- | --- | --- |\n| Ada | 1815 | London |\n\ntwo".into());
    assert_eq!(got[1].kind, BlockKind::Text);
    assert_eq!(got[1].text.text, "quite other words");
    assert_ne!(got[1].id.0, 2, "not the file under its id");
    let t = table_of(&got[2]);
    assert!(t.header && t.widths.is_none(), "another table: {t:?}");
    all_kept(&rewritten(&was, |_| "one\n\ntwo".into()), &[was[0].clone(), was[3].clone()]);
}

/// Two tables swapped, one changed: each has its own widths.
#[test]
fn two_tables_are_not_mixed_up() {
    let was = [prices(1), text(2, "and"), table(3, &[&["Ada", "London"], &["Alan", "Bletchley"]], &[70., 300.])];
    let got = rewritten(&was, |_| "| Ada | London |\n| --- | --- |\n| Alan | Manchester |\n\nand\n\n| Bakery | 12 |\n| --- | --- |\n| Books | 30 |".into());
    assert_eq!(ids(&got), [3, 2, 1]);
    assert_eq!(got[0].kind, table(3, &[&["Ada", "London"], &["Alan", "Manchester"]], &[70., 300.]).kind);
    assert_eq!(got[2].kind, was[0].kind);
}

/// The same rule for anything else Markdown can't hold, left as it was.
#[test]
fn other_blocks_left_as_they_were_stay_whole() {
    let mut under = text(1, "");
    under.text.push("under", Marks { underline: true, ..Default::default() });
    under.text.push(" lined", Marks::default());
    let picture = Block::new(BlockId(2), BlockKind::Image { src: "a.png".into(), alt: Some("A".into()), width: Some(240.) });
    let mut linked = prices(3);
    linked.anchor = Some("3b7714".into());
    let callout = Block { text: RichText::plain("Mind this"), ..Block::new(BlockId(4), BlockKind::Callout) };
    let was = [under, picture, linked, callout, text(5, "end")];
    all_kept(&rewritten(&was, |md| md.replace("end", "the end"))[..4], &was[..4]);
}

fn deep(depth: u8, b: Block) -> Block {
    Block { depth, ..b }
}

/// Each block as its indent and words, an empty line as `""`.
fn shape(blocks: &[Block]) -> Vec<(u8, &str)> {
    blocks.iter().map(|b| (b.depth, b.text.text.as_str())).collect()
}

/// Empty lines (at the start, twice, before a list, at the end) and
/// indents outside a list.
fn spaced() -> Vec<Block> {
    let item = |id, s| Block { text: RichText::plain(s), ..Block::new(BlockId(id), BlockKind::Bullet) };
    vec![
        text(1, ""),
        text(2, "The first line here"),
        text(3, ""),
        text(4, ""),
        deep(2, text(5, "The second line here")),
        deep(1, text(6, "The third line here")),
        text(7, ""),
        item(8, "an item"),
        deep(1, text(9, "under the item")),
        text(10, ""),
        deep(1, text(11, "after the list")),
        text(12, ""),
    ]
}

#[test]
fn empty_lines_and_indents_left_alone_stay() {
    let was = spaced();
    all_kept(&rewritten(&was, |md| md), &was);
    // The AI's own spacing between paragraphs says nothing.
    all_kept(&rewritten(&was, |md| { let mut m = md; while m.contains("\n\n\n") { m = m.replace("\n\n\n", "\n\n") } m }), &was);
    // A few words changed: the same lines.
    let mut want = was.clone();
    want[4].text = RichText::plain("The second line there");
    all_kept(&rewritten(&was, |md| md.replace("second line here", "second line there")), &want);
}

/// One paragraph in other words: what's beside it follows the AI's text,
/// everything elsewhere stays.
#[test]
fn a_changed_paragraph_changes_no_spacing_elsewhere() {
    let got = rewritten(&spaced(), |md| md.replace("The first line here", "Something else entirely"));
    let want = [
        (0, "Something else entirely"), (2, "The second line here"), (1, "The third line here"), (0, ""), (0, "an item"), (1, "under the item"), (0, ""),
        (1, "after the list"), (0, ""),
    ];
    assert_eq!(shape(&got), want);
}

/// A paragraph put above indented ones: they keep their ids and indents.
#[test]
fn a_new_paragraph_moves_no_indent() {
    let was = [deep(1, text(1, "alpha beta")), deep(2, text(2, "gamma delta"))];
    let got = rewritten(&was, |md| format!("new\n\n{md}"));
    assert_eq!(shape(&got), [(0, "new"), (1, "alpha beta"), (2, "gamma delta")]);
    assert_eq!(ids(&got)[1..], [1, 2]);
    // Nor any list item's id, where its indent has no item above it.
    let item = |id, s| Block { depth: 1, text: RichText::plain(s), ..Block::new(BlockId(id), BlockKind::Bullet) };
    let got = rewritten(&[item(1, "alpha"), item(2, "beta")], |md| format!("- new\n{md}"));
    assert_eq!(got.iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>(), ["new", "alpha", "beta"]);
    assert_eq!(ids(&got)[1..], [1, 2]);
}

/// A quote is the same one by all its lines, not its first only.
#[test]
fn a_changed_quote_keeps_the_spacing_beside_it() {
    let quote = Block { children: vec![text(4, "with a much longer second line under it")], text: RichText::plain("Short"), ..Block::new(BlockId(3), BlockKind::Quote) };
    let was = [text(1, "one"), text(2, ""), deep(1, quote), text(5, ""), text(6, "two")];
    let got = rewritten(&was, |md| md.replace("Short", "Brief"));
    assert_eq!((ids(&got), got[2].depth), (vec![1, 2, 3, 5, 6], 1));
}

#[test]
fn what_the_ai_restructured_is_followed() {
    // Taken out, with the empty lines beside it.
    let got = rewritten(&spaced(), |md| md.replace("The second line here\n", ""));
    assert_eq!(shape(&got)[..3], [(0, ""), (0, "The first line here"), (1, "The third line here")]);
    // A paragraph between, and one after the end.
    let was = [text(1, "one"), text(2, ""), text(3, "two"), text(4, "")];
    let got = rewritten(&was, |_| "one\n\nnew\n\ntwo\n\nlast".into());
    assert_eq!(shape(&got), [(0, "one"), (0, "new"), (0, "two"), (0, "last")]);
    // Indented text made a heading, or put into a list: as the AI has it.
    let was = [text(1, "one"), deep(1, text(2, "two words"))];
    assert_eq!(shape(&rewritten(&was, |_| "one\n\n## two words".into())), [(0, "one"), (0, "two words")]);
    assert_eq!(shape(&rewritten(&was, |_| "- one\n\n  two words".into())), [(0, "one"), (1, "two words")]);
    // Put right after a list, its indent would make it the item's.
    let got = rewritten(&was, |_| "- an item\n\ntwo words".into());
    assert_eq!(shape(&got), [(0, "an item"), (0, "two words")]);
    // All of it gone.
    assert!(rewritten(&spaced(), |_| String::new()).is_empty());
}

/// What `read_depths` says of indents is what Markdown does with them.
#[test]
fn read_depths_are_markdowns() {
    let kinds = [BlockKind::Text, BlockKind::Bullet, BlockKind::Ordered, BlockKind::Heading { level: 2 }];
    let one = |n: usize| (0..3).map(move |i| (n / 12usize.pow(i)) % 12);
    for n in 0..12usize.pow(3) {
        let blocks: Vec<Block> = one(n).enumerate().map(|(i, k)| Block { depth: (k % 3) as u8, text: RichText::plain(format!("w{i}")), ..Block::new(BlockId(i as u64 + 1), kinds[k / 3].clone()) }).collect();
        let back = learning_skills_core::format::markdown::from_markdown(&learning_skills_core::format::markdown::to_markdown(&learning_skills_core::Document { blocks: blocks.clone(), ..Default::default() }));
        if back.len() != blocks.len() {
            continue;
        }
        let depths: Vec<u8> = back.iter().map(|b| b.depth).collect();
        assert_eq!(super::same::read_depths(&blocks), depths, "{:?}", blocks.iter().map(|b| (b.depth, &b.kind)).collect::<Vec<_>>());
    }
}

/// ⌘Z takes the AI's rewrite back in one step, spacing and all.
#[gpui::test]
fn one_undo_takes_a_rewrite_back(cx: &mut gpui::TestAppContext) {
    use crate::recording::tests::{edit, guard, note, open};
    let _g = guard("ai-spacing");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    edit(&ws, cx, |c| {
        c.doc.blocks = spaced();
        c.touch();
    });
    cx.run_until_parked();
    let blocks = |cx: &mut gpui::VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone());
    let before = blocks(cx);
    let args = json!({ "id_or_slug": n.0.to_string(), "markdown": "all\n\nnew" });
    ws.update(cx, |ws, cx| ws.apply_tool_call("write_note", &args, crate::mcp::Asked::Yes, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(shape(&blocks(cx)), [(0, "all"), (0, "new")]);
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!(blocks(cx), before);
}
