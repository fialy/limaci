//! Small edits by block (docs/tasks/agent-speed.md, phase 3, part 1):
//! `append_to_note`, `insert_after_block` and `replace_block` change one
//! place in a note and keep every rule `write_note` keeps: the ids of every
//! other block, locked and hands-off notes, the asking card, one undo step,
//! and a normal body change in the sync log.

use crate::app::Workspace;
use crate::mcp::{Asked, Ctx, Outcome, apply, apply_checked};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::ai_access::{AiAccess, Trust};
use learning_skills_core::format::markdown::from_markdown;
use learning_skills_core::{BlockId, DocId, Library};
use serde_json::{Value, json};

/// A note "one / two / three" with ids 101-103, and a nested list under
/// "three" whose items are 104 and 105.
fn note() -> (Library, DocId) {
    let mut lib = Library::new();
    let id = lib.create_note("Note", None).unwrap();
    let mut blocks = from_markdown("one\n\ntwo\n\nthree\n\n- item\n  - inner");
    let mut n = 101;
    fn number(bs: &mut [learning_skills_core::Block], n: &mut u64) {
        for b in bs {
            b.id = BlockId(*n);
            *n += 1;
            number(&mut b.children, n);
        }
    }
    number(&mut blocks, &mut n);
    lib.get_mut(id).unwrap().blocks = blocks;
    (lib, id)
}

/// Every block as (id, text), in reading order (nested ones too).
fn shape(lib: &Library, id: DocId) -> Vec<(u64, String)> {
    fn walk(bs: &[learning_skills_core::Block], out: &mut Vec<(u64, String)>) {
        for b in bs {
            out.push((b.id.0, b.text.text.clone()));
            walk(&b.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&lib.get(id).unwrap().blocks, &mut out);
    out
}

fn run(lib: &mut Library, tool: &str, args: Value) -> Result<Vec<Value>, String> {
    let dir = std::env::temp_dir().join(format!("lsa-blocks-{}-{:?}", std::process::id(), std::thread::current().id()));
    let r = apply(lib, &Ctx { assets: &dir.join("assets"), web_ok: false }, &Default::default(), tool, &args);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn is_new(id: u64) -> bool {
    !(101..=105).contains(&id) && id < 1 << 63
}

#[test]
fn appending_adds_blocks_at_the_end_and_keeps_every_other_id() {
    let (mut lib, id) = note();
    let before = shape(&lib, id);
    run(&mut lib, "append_to_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "four\n\nfive" })).unwrap();
    let after = shape(&lib, id);
    assert_eq!(after[..before.len()], before[..], "every block before is as it was, with its id");
    let new: Vec<_> = after[before.len()..].to_vec();
    assert_eq!(new.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), ["four", "five"]);
    assert!(new.iter().all(|(i, _)| is_new(*i)) && new[0].0 != new[1].0, "{new:?}");
    assert_eq!(lib.get(id).unwrap().blocks.last().unwrap().depth, 0);
    assert!(lib.is_dirty(id));
}

#[test]
fn inserting_after_a_block_puts_it_there_at_that_depth_and_keeps_every_other_id() {
    let (mut lib, id) = note();
    run(&mut lib, "insert_after_block", json!({ "id_or_slug": id.0.to_string(), "block": 102, "markdown": "two and a half" })).unwrap();
    let after = shape(&lib, id);
    let texts: Vec<_> = after.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, ["one", "two", "two and a half", "three", "item", "inner"]);
    let ids: Vec<_> = after.iter().map(|(i, _)| *i).collect();
    assert_eq!([ids[0], ids[1], ids[3], ids[4], ids[5]], [101, 102, 103, 104, 105]);
    assert!(is_new(ids[2]), "{ids:?}");
    // After a nested item: at its depth, among its siblings.
    let (mut lib, id) = note();
    let inner = shape(&lib, id)[4].0;
    let depth = |lib: &Library, bid: u64| {
        fn find(bs: &[learning_skills_core::Block], bid: u64) -> Option<u8> {
            bs.iter().find_map(|b| (b.id.0 == bid).then_some(b.depth).or_else(|| find(&b.children, bid)))
        }
        find(&lib.get(id).unwrap().blocks, bid).unwrap()
    };
    let want = depth(&lib, inner);
    run(&mut lib, "insert_after_block", json!({ "id_or_slug": id.0.to_string(), "block": inner.to_string(), "markdown": "- another inner" })).unwrap();
    let after = shape(&lib, id);
    assert_eq!(after.iter().map(|(i, _)| *i).filter(|i| (101..=105).contains(i)).count(), 5);
    let added = after.iter().find(|(_, t)| t == "another inner").expect("inserted").0;
    assert_eq!(depth(&lib, added), want);
}

#[test]
fn replacing_a_block_keeps_its_id_and_every_other_one() {
    let (mut lib, id) = note();
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": 102, "markdown": "two, reworded" })).unwrap();
    let after = shape(&lib, id);
    assert_eq!(after[1], (102, "two, reworded".to_string()), "the block keeps its id: it's the same block, edited");
    assert_eq!(after.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [101, 102, 103, 104, 105]);
    // One block made into two: the first is the block, the second is new.
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": 103, "markdown": "three\n\nthree and more" })).unwrap();
    let after = shape(&lib, id);
    assert_eq!(after[2], (103, "three".to_string()));
    assert!(is_new(after[3].0) && after[3].1 == "three and more", "{after:?}");
    assert_eq!([after[0].0, after[1].0, after[4].0, after[5].0], [101, 102, 104, 105]);
    // Empty: the block is removed, the rest stay.
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": 101, "markdown": "" })).unwrap();
    assert_eq!(shape(&lib, id)[0], (102, "two, reworded".to_string()));
}

#[test]
fn a_block_that_isnt_there_changes_nothing() {
    let (mut lib, id) = note();
    let before = lib.get(id).unwrap().clone();
    for tool in ["insert_after_block", "replace_block"] {
        for block in [json!(999), json!("not a number"), Value::Null] {
            let e = run(&mut lib, tool, json!({ "id_or_slug": id.0.to_string(), "block": block, "markdown": "x" })).expect_err(tool);
            assert!(e.contains("block"), "{tool}: {e}");
        }
    }
    assert_eq!(lib.get(id).unwrap(), &before);
}

/// `read_note` with `blocks` gives each block's id and Markdown, so a
/// small edit can name the block; without it, as before.
#[test]
fn read_note_gives_block_ids_when_asked() {
    let (mut lib, id) = note();
    let plain = run(&mut lib, "read_note", json!({ "id_or_slug": id.0.to_string() })).unwrap();
    let plain: Value = serde_json::from_str(plain[0]["text"].as_str().unwrap()).unwrap();
    assert!(plain["markdown"].is_string() && plain.get("blocks").is_none(), "unchanged without `blocks`");
    let r = run(&mut lib, "read_note", json!({ "id_or_slug": id.0.to_string(), "blocks": true })).unwrap();
    let v: Value = serde_json::from_str(r[0]["text"].as_str().unwrap()).unwrap();
    let blocks = v["blocks"].as_array().expect("blocks");
    let ids: Vec<&str> = blocks.iter().map(|b| b["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["101", "102", "103", "104", "105"]);
    assert_eq!(blocks[1]["markdown"], "two");
    assert!(blocks[4]["markdown"].as_str().unwrap().contains("inner"));
}

/// Block ids go to the AI and come back as text. They're 63-bit, and
/// Claude Code (JavaScript) rounds a JSON number past 2^53, so a block
/// named by a number was never found.
#[test]
fn block_ids_go_out_and_come_back_as_text() {
    const LONG: u64 = 6_917_529_027_641_081_857;
    for (tool, arg) in [("insert_after_block", "block"), ("replace_block", "block"), ("add_svg", "after_block"), ("add_page", "after_block")] {
        let specs = crate::mcp::tool_specs_pub();
        let spec = specs.iter().find(|t| t["name"] == tool).unwrap();
        assert_eq!(spec["inputSchema"]["properties"][arg]["type"], "string", "{tool}");
    }
    let (mut lib, id) = note();
    lib.get_mut(id).unwrap().blocks[1].id = BlockId(LONG);
    let s = id.0.to_string();
    let reply = |r: Vec<Value>| serde_json::from_str::<Value>(r[0]["text"].as_str().unwrap()).unwrap();
    let read = reply(run(&mut lib, "read_note", json!({ "id_or_slug": s, "blocks": true })).unwrap());
    let block = read["blocks"][1]["id"].clone();
    assert_eq!(block, json!(LONG.to_string()), "read_note");
    let found = reply(run(&mut lib, "search", json!({ "query": "two" })).unwrap());
    assert_eq!(found[0]["blocks"][0]["id"], block, "search");
    run(&mut lib, "insert_after_block", json!({ "id_or_slug": s, "block": block, "markdown": "after two" })).unwrap();
    run(&mut lib, "replace_block", json!({ "id_or_slug": s, "block": block, "markdown": "TWO" })).unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><circle cx="20" cy="20" r="9"/></svg>"#;
    run(&mut lib, "add_svg", json!({ "note": s, "svg": svg, "after_block": block })).unwrap();
    let now = &lib.get(id).unwrap().blocks;
    assert_eq!((now[1].id.0, now[1].text.text.as_str()), (LONG, "TWO"));
    assert!(matches!(now[2].kind, learning_skills_core::BlockKind::Image { .. }), "the drawing is right after its block");
    assert_eq!(now[3].text.text, "after two");
}

/// Text or a whole number comes in, as older callers send it. The number
/// JavaScript makes of a long id is another number: refused, and never
/// taken for the block it's nearest to.
#[test]
fn a_rounded_block_id_is_refused_and_an_exact_number_still_works() {
    const LONG: u64 = 7_318_349_394_477_056_213;
    let rounded = LONG as f64 as u64;
    assert_ne!(rounded, LONG);
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><circle cx="20" cy="20" r="9"/></svg>"#;
    let html = "<!DOCTYPE html><html><head><title>Try it</title></head><body>hello</body></html>";
    let call = |lib: &mut Library, id: DocId, tool: &str, block: Value| {
        let s = id.0.to_string();
        let args = match tool {
            "add_svg" => json!({ "note": s, "svg": svg, "after_block": block }),
            "add_page" => json!({ "note": s, "title": "Try it", "html": html, "after_block": block }),
            _ => json!({ "id_or_slug": s, "block": block, "markdown": "new" }),
        };
        run(lib, tool, args)
    };
    for tool in ["insert_after_block", "replace_block", "add_svg", "add_page"] {
        let (mut lib, id) = note();
        lib.get_mut(id).unwrap().blocks[1].id = BlockId(LONG);
        let before = lib.get(id).unwrap().clone();
        for bad in [json!(rounded), json!(rounded.to_string()), json!(LONG as f64), json!(-1), json!(1.5), json!("")] {
            let e = call(&mut lib, id, tool, bad.clone()).expect_err(tool);
            assert!(e.contains("block"), "{tool} {bad}: {e}");
            assert_eq!(lib.get(id).unwrap(), &before, "{tool} {bad}");
        }
        for good in [json!(LONG), json!(LONG.to_string())] {
            call(&mut lib, id, tool, good.clone()).unwrap_or_else(|e| panic!("{tool} {good}: {e}"));
        }
        assert_eq!(lib.get(id).unwrap().blocks[1].id, BlockId(LONG), "{tool}");
    }
}

/// The descriptions steer a small edit to the block tools.
#[test]
fn the_descriptions_point_small_edits_at_the_block_tools() {
    let specs = crate::mcp::tool_specs_pub();
    let desc = |n: &str| specs.iter().find(|t| t["name"] == n).unwrap_or_else(|| panic!("{n}"))["description"].as_str().unwrap().to_string();
    assert!(desc("write_note").contains("replace_block"), "{}", desc("write_note"));
    assert!(desc("search").contains("replace_block"), "{}", desc("search"));
    for t in ["append_to_note", "insert_after_block", "replace_block"] {
        assert!(crate::mcp::TOOLS.contains(&t), "{t}");
        assert!(!desc(t).is_empty());
    }
}

// ---- locked, hands-off, asking ----

fn checked(lib: &mut Library, access: &AiAccess, tool: &str, args: Value, asked: Asked) -> Result<Outcome, String> {
    let assets = std::env::temp_dir().join(format!("lsa-blocks-{}", std::process::id())).join("assets");
    apply_checked(lib, &Ctx { assets: &assets, web_ok: false }, access, tool, &args, asked)
}

fn calls(id: DocId) -> [(&'static str, Value); 3] {
    let s = id.0.to_string();
    [
        ("append_to_note", json!({ "id_or_slug": s, "markdown": "x" })),
        ("insert_after_block", json!({ "id_or_slug": s, "block": 101, "markdown": "x" })),
        ("replace_block", json!({ "id_or_slug": s, "block": 101, "markdown": "x" })),
    ]
}

#[test]
fn a_locked_note_doesnt_exist_and_a_hands_off_one_is_never_changed() {
    let (mut lib, id) = note();
    let before = lib.get(id).unwrap().clone();
    for (tool, args) in calls(id) {
        for asked in [Asked::No, Asked::Yes] {
            let locked = AiAccess::new(Trust::EditsAllowed, [id], []);
            let e = checked(&mut lib, &locked, tool, args.clone(), asked).expect_err(tool);
            assert!(e.contains("no such note"), "{tool}: {e}");
            let hands_off = AiAccess::new(Trust::EditsAllowed, [], [id]);
            let e = checked(&mut lib, &hands_off, tool, args.clone(), asked).expect_err(tool);
            assert!(e.contains("hands-off") || e.contains("can't change"), "{tool}: {e}");
        }
    }
    assert_eq!(lib.get(id).unwrap(), &before);
}

#[test]
fn each_asks_first_when_every_change_asks_and_is_refused_read_only() {
    let (mut lib, id) = note();
    let before = lib.get(id).unwrap().clone();
    for (tool, args) in calls(id) {
        let ask = AiAccess::new(Trust::AskEach, [], []);
        match checked(&mut lib, &ask, tool, args.clone(), Asked::No) {
            Ok(Outcome::Ask(q)) => assert!(q.contains("Note"), "{tool}: {q}"),
            other => panic!("{tool}: {other:?}"),
        }
        let ro = AiAccess::new(Trust::ReadOnly, [], []);
        assert!(checked(&mut lib, &ro, tool, args.clone(), Asked::No).is_err(), "{tool}");
    }
    assert_eq!(lib.get(id).unwrap(), &before, "nothing changed before an answer");
}

// ---- through the app: one undo step, and a normal edit in the sync log ----

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

fn call(tool: &str, args: Value, cx: &mut VisualTestContext) -> Result<Vec<Value>, String> {
    let (reply, got) = std::sync::mpsc::channel();
    let tool = tool.to_string();
    gpui::TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new(tool, args, reply), cx));
    cx.run_until_parked();
    got.recv().unwrap()
}

/// The body changes the log holds, newest last.
fn bodies() -> Vec<String> {
    let mut out = Vec::new();
    crate::persistence::with_conn(|c| {
        for (ch, _, _) in learning_skills_store::log::pending(c).unwrap() {
            if let learning_skills_store::change::Op::NoteBodySet { body, .. } = ch.op {
                out.push(body);
            }
        }
    });
    out
}

#[gpui::test]
fn each_block_edit_undoes_in_one_step_and_syncs_as_a_body_change(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("block-edits");
    let _turn = crate::ai_ask::tests::turn();
    crate::persistence::with_conn(|c| learning_skills_store::log::enable_sync(c, None).unwrap());
    let (ws, cx) = open(cx);
    let made = call("create_note", json!({ "title": "SYNC TEST blocks", "markdown": "one\n\ntwo\n\nthree" }), cx).unwrap();
    let v: Value = serde_json::from_str(made[0]["text"].as_str().unwrap()).unwrap();
    let id = DocId(v["id"].as_u64().unwrap());
    let s = id.0.to_string();
    let two = ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).unwrap().blocks[1].id.0);
    for (tool, args, shows) in [
        ("append_to_note", json!({ "id_or_slug": s, "markdown": "four" }), "four"),
        ("insert_after_block", json!({ "id_or_slug": s, "block": two, "markdown": "two and a half" }), "two and a half"),
        ("replace_block", json!({ "id_or_slug": s, "block": two, "markdown": "two, reworded" }), "two, reworded"),
    ] {
        let before = ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).cloned().unwrap());
        // As if pushed: an unsent change would take the next body in.
        crate::persistence::with_conn(|c| {
            c.execute("UPDATE pending_changes SET sent = 1", []).unwrap();
        });
        let logged = bodies().len();
        let r = call(tool, args, cx);
        assert!(r.is_ok(), "{tool}: {r:?}");
        let after = bodies();
        assert_eq!(after.len(), logged + 1, "{tool}: one body change in the log");
        assert!(after.last().unwrap().contains(shows), "{tool}: {}", after.last().unwrap());
        // One undo step gives the note back exactly, ids and all.
        let undone = ws.update(cx, |ws, cx| ws.undo_ai_action(cx));
        assert!(undone.is_some(), "{tool}: undoable");
        cx.run_until_parked();
        // All but its modified time: the undo is a change of its own, at
        // the clock's second (under load, often a second after `before`).
        let mut now = ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).cloned().unwrap());
        assert!(now.modified_at >= before.modified_at, "{tool}");
        now.modified_at = before.modified_at;
        assert_eq!(now, before, "{tool}: undone in one step");
    }
}

// ---- a block with blocks under it (`children`, as a note loaded from
// the store can have) ----

/// "one", then "parent" (201, depth 1) with "kid a" (202) and "kid b"
/// (203) under it, then "after".
fn parent_note() -> (Library, DocId) {
    let mut lib = Library::new();
    let id = lib.create_note("Note", None).unwrap();
    let mut bs = from_markdown("one\n\nparent\n\nkid a\n\nkid b\n\nafter");
    for (b, n) in bs.iter_mut().zip([101, 201, 202, 203, 102]) {
        b.id = BlockId(n);
    }
    let kids: Vec<_> = bs.drain(2..4).map(|mut k| {
        k.depth = 2;
        k
    }).collect();
    bs[1].depth = 1;
    bs[1].children = kids;
    lib.get_mut(id).unwrap().blocks = bs;
    (lib, id)
}

/// The note's blocks as (id, text, depth), the ones under another as
/// "  " + text.
fn tree(lib: &Library, id: DocId) -> Vec<(u64, String, u8)> {
    fn walk(bs: &[learning_skills_core::Block], lead: &str, out: &mut Vec<(u64, String, u8)>) {
        for b in bs {
            out.push((b.id.0, format!("{lead}{}", b.text.text), b.depth));
            walk(&b.children, &format!("{lead}  "), out);
        }
    }
    let mut out = Vec::new();
    walk(&lib.get(id).unwrap().blocks, "", &mut out);
    out
}

/// Replacing a block keeps what's under it: read_note's blocks show each
/// on its own, so the model can't see they'd go with it.
#[test]
fn replacing_a_block_keeps_the_blocks_under_it() {
    let (mut lib, id) = parent_note();
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": 201, "markdown": "parent, reworded" })).unwrap();
    let t = tree(&lib, id);
    let names: Vec<_> = t.iter().map(|(i, s, _)| (*i, s.as_str())).collect();
    assert_eq!(names, [(101, "one"), (201, "parent, reworded"), (202, "  kid a"), (203, "  kid b"), (102, "after")]);
    // Into two blocks: they go under the last.
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": 201, "markdown": "first\n\nsecond" })).unwrap();
    let t = tree(&lib, id);
    let names: Vec<_> = t.iter().map(|(_, s, _)| s.as_str()).collect();
    assert_eq!(names, ["one", "first", "second", "  kid a", "  kid b", "after"]);
    assert_eq!([t[3].0, t[4].0], [202, 203]);
}

/// Removing a block lifts what's under it into its place, at its depth.
#[test]
fn removing_a_block_lifts_the_blocks_under_it_into_its_place() {
    let (mut lib, id) = parent_note();
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": 201, "markdown": "" })).unwrap();
    let t = tree(&lib, id);
    assert_eq!(
        t,
        [(101, "one".to_string(), 0), (202, "kid a".to_string(), 1), (203, "kid b".to_string(), 1), (102, "after".to_string(), 0)]
    );
}
