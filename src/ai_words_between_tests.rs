//! What the person, or a sync, put into a note after the AI read it and
//! before it writes: the write is refused, nothing in the note changes,
//! and the AI reads it again (`mcp::known`). Made-up notes, a pretend AI.
use crate::ai_journal::{self, Applying};
use crate::app::Workspace;
use crate::mcp::known::{BLOCK_CHANGED, KEEPS_CHANGING, NOTE_CHANGED};
use crate::mcp::{Asked, Outcome};
use crate::phone_harness_tests::{mac_round, note_from_phone, open, pair_phone, stop_hub};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::editor::{Pos, Sel};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, format::markdown};
use serde_json::json;

const NOTE: &str = "First.\n\nSecond.\n\nThird.";
/// What the AI makes of it: only the second paragraph is changed.
const BY_AI: &str = "First.\n\nSecond, by the AI.\n\nThird.";

fn tried(ws: &Entity<Workspace>, turn: u64, tool: &str, args: serde_json::Value, cx: &mut VisualTestContext) -> Result<Outcome, String> {
    let _t = Applying::new(Some(turn));
    let r = ws.update_in(cx, |ws, window, cx| ws.apply_call(tool, &args, Asked::No, window, cx));
    cx.run_until_parked();
    r
}

fn call(ws: &Entity<Workspace>, turn: u64, tool: &str, args: serde_json::Value, cx: &mut VisualTestContext) -> String {
    match tried(ws, turn, tool, args, cx) {
        Ok(Outcome::Done(parts)) => parts.iter().filter_map(|p| p["text"].as_str()).collect(),
        r => panic!("{tool}: {r:?}"),
    }
}

/// `words` at the end of block `i` of the open note, as typed.
fn type_at_end(ws: &Entity<Workspace>, i: usize, words: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let b = &ed.core.doc.blocks[i];
            ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: b.text.text.len() }));
            ed.core.insert(words);
        })
    });
    cx.run_until_parked();
}

fn add(ws: &Entity<Workspace>, at: usize, b: Vec<Block>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            for (n, b) in b.into_iter().enumerate() {
                ed.core.doc.blocks.insert(at + n, Block { id: BlockId(900 + n as u64), ..b });
            }
            ed.core.touch();
        })
    });
    cx.run_until_parked();
}

fn shown(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> String {
    ws.update(cx, |ws, cx| ws.save_current(cx));
    let doc = crate::persistence::open_library().unwrap().get(id).unwrap().clone();
    markdown::to_markdown(&learning_skills_core::Document { blocks: doc.blocks, ..Default::default() })
}

#[gpui::test]
fn what_came_between_the_ais_reading_and_its_writing(cx: &mut TestAppContext) {
    let _h = (crate::design::theme_tests::hold_look(), crate::ai_ask::tests::turn());
    let dir = crate::persistence::TestDir::new("ai-words-between");
    let (ws, cx) = open(cx);
    ai_journal::journal().entries.clear();
    ai_journal::as_at_launch();
    let phone = pair_phone(&ws, &dir, cx);
    for (case, mark) in [
        ("words from the phone in a paragraph the AI leaves", "MARK"),
        ("a paragraph taken out", "Third."),
        ("a new paragraph", "MARK"),
        ("words in a paragraph the AI leaves", "MARK"),
        ("words in the paragraph the AI changes", "MARK"),
        ("a table", "MARK"),
        ("a file", "MARK"),
        ("a picture", "MARK"),
        ("a paragraph from the phone", "MARK"),
    ] {
        let (id, uid) = note_from_phone(&phone, &format!("SYNC TEST {case}"), NOTE, &ws, cx);
        ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
        cx.run_until_parked();
        let arg = id.0.to_string();
        let turn = ai_journal::new_turn();
        call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
        let md = |md: &str| markdown::from_markdown(md);
        match case {
            "a new paragraph" => add(&ws, 1, md("MARK"), cx),
            "words in a paragraph the AI leaves" => type_at_end(&ws, 0, " MARK", cx),
            "words in the paragraph the AI changes" => type_at_end(&ws, 1, " MARK", cx),
            "a table" => add(&ws, 1, md("| MARK | b |\n|---|---|\n| c | d |"), cx),
            "a file" => add(&ws, 1, vec![Block::new(BlockId(0), BlockKind::File { path: "MARK.pdf".into(), name: "MARK".into() })], cx),
            "a picture" => add(&ws, 1, vec![Block::new(BlockId(0), BlockKind::Image { src: "MARK.png".into(), alt: None, width: None })], cx),
            "a paragraph from the phone" => phone.engine.set_markdown(uid, "First.\n\nMARK\n\nSecond.\n\nThird.".into()).map(drop).unwrap(),
            "words from the phone in a paragraph the AI leaves" => phone.engine.set_markdown(uid, "First. MARK\n\nSecond.\n\nThird.".into()).map(drop).unwrap(),
            _ => ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| {
                ed.core.doc.blocks.pop();
                ed.core.touch();
            })),
        }
        // The one before may still be ending.
        std::thread::sleep(std::time::Duration::from_millis(300));
        phone.sync();
        mac_round(&ws, cx);
        let taken_out = mark == "Third.";
        assert_eq!(shown(&ws, id, cx).contains(mark), !taken_out, "{case}: it's in the note before the AI writes");
        let before = shown(&ws, id, cx);
        let steps = ai_journal::journal().entries.len();
        let no = tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": BY_AI }), cx).unwrap_err();
        assert_eq!(no, NOTE_CHANGED, "{case}");
        assert_eq!(crate::live_steps::Why::of_error(&no), crate::live_steps::Why::Changed);
        assert_eq!(shown(&ws, id, cx), before, "{case}: nothing changed");
        assert_eq!(ai_journal::journal().entries.len(), steps, "{case}: no step to undo");
        // Read again, its change goes in beside what was added.
        call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
        let new = before.replace("Second.", "Second, by the AI.");
        call(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": new }), cx);
        let after = shown(&ws, id, cx);
        assert!(after.contains("Second, by the AI."), "{case}: {after}");
        assert_eq!(after.contains(mark), !taken_out, "{case}: {after}");
    }
    stop_hub(&ws, cx);
}

/// A window with a note of its own open: its id and slug.
fn with_note(cx: &mut TestAppContext) -> (Entity<Workspace>, DocId, String, &mut VisualTestContext) {
    let (ws, cx) = open(cx);
    ai_journal::journal().entries.clear();
    ai_journal::as_at_launch();
    let (id, slug) = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("SYNC TEST a", None).unwrap();
            sh.library.get_mut(id).unwrap().blocks = markdown::from_markdown(NOTE);
            crate::persistence::save_changes(&mut sh.library);
            (id, sh.library.slug(id).unwrap().to_string())
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
    (ws, id, slug, cx)
}

fn held(name: &str) -> impl Sized {
    (crate::design::theme_tests::hold_look(), crate::ai_ask::tests::turn(), crate::persistence::TestDir::new(name))
}

fn block(ws: &Entity<Workspace>, i: usize, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[i].id.0.to_string())
}

/// The AI's own changes are no one else's; what was typed before one of
/// them still is.
#[gpui::test]
fn the_ais_own_changes_do_not_count(cx: &mut TestAppContext) {
    let _h = held("ai-own-changes");
    let (ws, id, _, cx) = with_note(cx);
    let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
    let second = block(&ws, 1, cx);
    call(&ws, turn, "read_note", json!({ "id_or_slug": arg, "blocks": true }), cx);
    call(&ws, turn, "append_to_note", json!({ "id_or_slug": arg, "markdown": "Fourth." }), cx);
    for text in ["Second, once.", "Second, twice."] {
        call(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": second, "markdown": text }), cx);
    }
    call(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": "First.\n\nThird.\n\nFourth." }), cx);
    call(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": "First.\n\nThird." }), cx);
    type_at_end(&ws, 0, " MARK", cx);
    call(&ws, turn, "append_to_note", json!({ "id_or_slug": arg, "markdown": "Last." }), cx);
    assert_eq!(tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": "First.\n\nThird.\n\nLast." }), cx).unwrap_err(), NOTE_CHANGED);
    assert!(shown(&ws, id, cx).contains("First. MARK"));
}

/// One it made itself, and typed into since.
#[gpui::test]
fn a_note_the_ai_made_and_typed_into_since(cx: &mut TestAppContext) {
    let _h = held("ai-made-typed");
    let (ws, _, _, cx) = with_note(cx);
    let turn = ai_journal::new_turn();
    let made: serde_json::Value = serde_json::from_str(&call(&ws, turn, "create_note", json!({ "title": "SYNC TEST made", "markdown": "One." }), cx)).unwrap();
    let arg = made["id"].to_string();
    call(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": "One, again." }), cx);
    ws.update_in(cx, |ws, window, cx| ws.open(DocId(arg.parse().unwrap()), window, cx));
    cx.run_until_parked();
    type_at_end(&ws, 0, " MARK", cx);
    assert_eq!(tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": "Two." }), cx).unwrap_err(), NOTE_CHANGED);
}

/// Someone who keeps typing: after a few refusals the AI is told another
/// way, which works. Nothing is ever written over.
#[gpui::test]
fn after_a_few_refusals_another_way(cx: &mut TestAppContext) {
    let _h = held("ai-keeps-typing");
    let (ws, id, _, cx) = with_note(cx);
    let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
    let third = block(&ws, 2, cx);
    let mut said = Vec::new();
    for n in 0..4 {
        call(&ws, turn, "read_note", json!({ "id_or_slug": arg, "blocks": true }), cx);
        type_at_end(&ws, 0, &format!(" M{n}"), cx);
        said.push(tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": BY_AI }), cx).unwrap_err());
    }
    assert_eq!(said, [NOTE_CHANGED, NOTE_CHANGED, KEEPS_CHANGING, KEEPS_CHANGING]);
    call(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": third, "markdown": "Third, by the AI." }), cx);
    assert_eq!(shown(&ws, id, cx).trim(), "First. M0 M1 M2 M3\n\nSecond.\n\nThird, by the AI.");
    // A new turn starts over.
    let next = ai_journal::new_turn();
    call(&ws, next, "read_note", json!({ "id_or_slug": arg }), cx);
    type_at_end(&ws, 0, " M4", cx);
    assert_eq!(tried(&ws, next, "write_note", json!({ "id_or_slug": arg, "markdown": BY_AI }), cx).unwrap_err(), NOTE_CHANGED);
}

/// One block: refused if words were typed into it, or it's to be removed;
/// words anywhere else don't matter.
#[gpui::test]
fn a_block_typed_into_is_not_replaced(cx: &mut TestAppContext) {
    let _h = held("ai-block-typed");
    let (ws, id, _, cx) = with_note(cx);
    let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
    let (first, second) = (block(&ws, 0, cx), block(&ws, 1, cx));
    call(&ws, turn, "read_note", json!({ "id_or_slug": arg, "blocks": true }), cx);
    type_at_end(&ws, 1, " MARK", cx);
    for text in ["Second, by the AI.", ""] {
        assert_eq!(tried(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": second, "markdown": text }), cx).unwrap_err(), BLOCK_CHANGED);
    }
    assert!(shown(&ws, id, cx).contains("Second. MARK"));
    call(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": first, "markdown": "First, by the AI." }), cx);
    // Found by a search, it has been read.
    call(&ws, turn, "search", json!({ "query": "MARK" }), cx);
    call(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": second, "markdown": "Second, by the AI. MARK" }), cx);
    assert_eq!(shown(&ws, id, cx).trim(), "First, by the AI.\n\nSecond, by the AI. MARK\n\nThird.");
}

/// The person isn't asked about a change that can't be made, and one they
/// say yes to after typing is refused too.
#[gpui::test]
fn no_question_for_a_note_that_changed(cx: &mut TestAppContext) {
    let _h = held("ai-changed-asks");
    let (ws, id, _, cx) = with_note(cx);
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, learning_skills_core::ai_access::Trust::AskEach.key());
    let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
    let write = json!({ "id_or_slug": arg, "markdown": BY_AI });
    call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
    assert!(matches!(tried(&ws, turn, "write_note", write.clone(), cx), Ok(Outcome::Ask(_))));
    type_at_end(&ws, 0, " MARK", cx);
    assert_eq!(tried(&ws, turn, "write_note", write.clone(), cx).unwrap_err(), NOTE_CHANGED);
    let _t = Applying::new(Some(turn));
    let yes = ws.update_in(cx, |ws, window, cx| ws.apply_call("write_note", &write, Asked::Yes, window, cx));
    assert_eq!(yes.unwrap_err(), NOTE_CHANGED);
    assert!(shown(&ws, id, cx).contains("First. MARK"));
}

/// The note given with a message is read at that moment, with each kind of
/// AI that is sent one, and in the next message as each has it then:
/// afresh, or (Ollama, whose history is kept) as it was.
#[gpui::test]
fn the_note_in_the_message_is_a_reading(cx: &mut TestAppContext) {
    use crate::app::Provider;
    let _h = held("ai-given-note");
    let (ws, id, slug, cx) = with_note(cx);
    let write = json!({ "id_or_slug": id.0.to_string(), "markdown": BY_AI });
    let providers = [
        Provider::Claude,
        Provider::Ollama,
        Provider::OpenRouter,
    ];
    for provider in providers {
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, _| {
                sh.library.get_mut(id).unwrap().blocks = markdown::from_markdown(NOTE);
                crate::persistence::save_changes(&mut sh.library);
            })
        });
        ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
        ws.update(cx, |ws, cx| {
            let doc = ws.lib(cx).get(id).unwrap().clone();
            ws.show_ai_edit(doc, cx);
        });
        cx.run_until_parked();
        // One message, answered; words typed; the next message.
        let send = |words: &str, cx: &mut VisualTestContext| -> u64 {
            ws.update(cx, |ws, cx| {
                ws.save_current(cx);
                ws.chat.update(cx, |c, cx| {
                    c.provider = provider;
                    match provider {
                        Provider::Claude => {
                            let (tx, rx) = async_channel::unbounded();
                            tx.send_blocking(crate::chat::RunEvent::Done).unwrap();
                            c.fake_runs.push_back(rx);
                        }
                        Provider::Ollama => {
                            let (tx, rx) = async_channel::unbounded();
                            tx.send_blocking(crate::ollama::OllamaEvent::Done(vec![json!({ "role": "system", "content": "the note as it was" })])).unwrap();
                            c.fake_ollama.push_back(rx);
                        }
                        _ => {
                            let (tx, rx) = async_channel::unbounded();
                            tx.send_blocking(crate::openrouter::Event::Done(Default::default())).unwrap();
                            c.fake_openrouter.push_back(rx);
                        }
                    }
                    assert!(c.start(None, words.into(), Some(slug.clone()), cx).is_ok());
                    c.journal_turn
                })
            })
        };
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.show_chat(None, Vec::new(), None)));
        let turn = send("Hello", cx);
        cx.run_until_parked();
        type_at_end(&ws, 0, " MARK", cx);
        assert_eq!(tried(&ws, turn, "write_note", write.clone(), cx).unwrap_err(), NOTE_CHANGED, "{provider:?}");
        let turn = send("Again", cx);
        cx.run_until_parked();
        let next = tried(&ws, turn, "write_note", write.clone(), cx);
        if provider == Provider::Ollama {
            assert_eq!(next.unwrap_err(), NOTE_CHANGED, "its history has the note as it was");
        } else {
            assert!(matches!(next, Ok(Outcome::Done(_))), "{provider:?}: given it as it is: {next:?}");
        }
    }
}

/// A recording's name is the person's words: one given since is kept. The
/// recording itself, beginning or ending, doesn't count as a change.
#[gpui::test]
fn a_recording_renamed_since_keeps_its_name(cx: &mut TestAppContext) {
    let _h = held("ai-renamed-clip");
    let (ws, id, _, cx) = with_note(cx);
    let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
    let clip = |src: &str, name: &str| Block {
        text: learning_skills_core::RichText::plain(name),
        anchor: Some("abc".into()),
        ..Block::new(BlockId(900), BlockKind::Audio { src: src.into(), duration_s: if src.is_empty() { 0. } else { 3. } })
    };
    let set = |b: Block, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| {
            ed.core.doc.blocks.retain(|b| b.id.0 != 900);
            ed.core.doc.blocks.insert(1, b);
            ed.core.touch();
        }));
        cx.run_until_parked();
    };
    call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
    // It begins, and ends: the AI's words go in beside it.
    set(clip("", ""), cx);
    call(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": BY_AI }), cx);
    set(clip("a.m4a", "Recording, today"), cx);
    call(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": BY_AI }), cx);
    let read = call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
    assert!(read.contains("Recording, today"), "{read}");
    set(clip("a.m4a", "Interview"), cx);
    let old = "First.\n\n<!-- audio: a.m4a (3.0s): Recording, today -->\n\nAll new.";
    assert_eq!(tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": old }), cx).unwrap_err(), NOTE_CHANGED);
    assert_eq!(tried(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": "900", "markdown": "Gone." }), cx).unwrap_err(), BLOCK_CHANGED);
    assert!(shown(&ws, id, cx).contains("Interview"));
}

/// A search hit cut short hasn't shown the end of a long block: words
/// added there are still unread.
#[gpui::test]
fn a_cut_search_hit_is_no_reading(cx: &mut TestAppContext) {
    let _h = held("ai-cut-hit");
    let (ws, id, _, cx) = with_note(cx);
    type_at_end(&ws, 1, &" long".repeat(100), cx);
    let (arg, turn, second) = (id.0.to_string(), ai_journal::new_turn(), block(&ws, 1, cx));
    call(&ws, turn, "read_note", json!({ "id_or_slug": arg, "blocks": true }), cx);
    type_at_end(&ws, 1, " MARK", cx);
    let hit = call(&ws, turn, "search", json!({ "query": "long" }), cx);
    assert!(hit.contains("\"cut\": true"), "{hit}");
    assert_eq!(tried(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": second, "markdown": "Short." }), cx).unwrap_err(), BLOCK_CHANGED);
}

/// Two blocks with the same recording: the name given to either counts.
#[gpui::test]
fn a_copied_recording_renamed_since_keeps_its_name(cx: &mut TestAppContext) {
    let _h = held("ai-renamed-copy");
    let (ws, id, _, cx) = with_note(cx);
    let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
    let clip = || Block { text: learning_skills_core::RichText::plain("Talk"), ..Block::new(BlockId(0), BlockKind::Audio { src: "a.m4a".into(), duration_s: 3. }) };
    add(&ws, 1, vec![clip(), clip()], cx);
    for i in [1, 2] {
        call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
        let old = shown(&ws, id, cx);
        ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| {
            ed.core.doc.blocks[i].text = learning_skills_core::RichText::plain(format!("Interview {i}"));
            ed.core.touch();
        }));
        cx.run_until_parked();
        assert_eq!(tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": old }), cx).unwrap_err(), NOTE_CHANGED, "{i}");
        assert!(shown(&ws, id, cx).contains(&format!("Interview {i}")));
    }
}

/// A sync that fails after it stored something reads the notes again
/// (`Workspace::end_round`), here between the AI's reading and its
/// writing. `real`: what it brought is in this note, or in another.
/// Nothing is parked in between: the round ends when the test says.
#[gpui::test]
fn a_failed_sync_that_reads_the_note_again(cx: &mut TestAppContext) {
    use crate::unsaved_sync_tests::{change_on_disk, fail, in_an_account, syncing, two_notes, type_in};
    let _h = held("ai-failed-sync");
    crate::persistence::fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    ai_journal::journal().entries.clear();
    ai_journal::as_at_launch();
    let (_, other) = two_notes(&ws, cx);
    in_an_account(&ws, cx);
    let rich = format!("First.\n\n[[{}]]\n\n- [ ] one\n\n| a | b |\n|---|---|\n| c | d |\n\n<!-- audio: old.m4a (3.0s): Talk -->\n\nSecond.\n\nLast.", "SYNC TEST two");
    for (n, (case, real, typed)) in [
        ("nothing new in the note", false, None),
        ("the phone's words in the note", true, None),
        ("words typed since, not saved yet", false, Some(true)),
        ("words typed before the reading, saved with it", false, Some(false)),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, _| {
                let id = sh.library.create_note(&format!("SYNC TEST {case}"), None).unwrap();
                sh.library.get_mut(id).unwrap().blocks = markdown::from_markdown(&rich);
                crate::persistence::save_changes(&mut sh.library);
                id
            })
        });
        ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
        cx.run_until_parked();
        // Spaces at an end aren't stored: the note read again hasn't them.
        type_at_end(&ws, 0, "  ", cx);
        // One runs; the AI leaves its line out when it writes.
        let running = 1;
        add(&ws, running, vec![Block::new(BlockId(0), BlockKind::Audio { src: "".into(), duration_s: 0. })], cx);
        let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
        let first = block(&ws, 0, cx);
        let read = |cx: &mut VisualTestContext| {
            let _t = Applying::new(Some(turn));
            let r = ws.update_in(cx, |ws, window, cx| ws.apply_call("read_note", &json!({ "id_or_slug": arg, "blocks": true }), Asked::No, window, cx));
            assert!(matches!(r, Ok(Outcome::Done(_))), "{case}: {r:?}");
        };
        if typed != Some(false) {
            read(cx);
        }
        // The recording ends.
        ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| {
            ed.core.doc.blocks[running].kind = BlockKind::Audio { src: format!("new{n}.m4a"), duration_s: 2. };
            ed.core.touch();
        }));
        ws.update(cx, |ws, cx| {
            ws.save_current(cx);
            ws.sync_with_account(cx);
        });
        assert!(syncing(&ws, cx), "{case}: a round is under way");
        change_on_disk(if real { id } else { other }, &format!("MARK{n}, from the iPhone"));
        crate::persistence::open().unwrap().execute("INSERT INTO applied_changes(change_id) VALUES (?)", [format!("from-the-iphone-{n}")]).unwrap();
        if let Some(since) = typed {
            fail();
            type_in(&ws, "TYPED ", cx);
            if !since {
                // (While saves fail, the AI's reading is refused too.)
                crate::persistence::fail_saves_for_test(None);
                read(cx);
            }
        }
        // The server can't be reached: the round fails, and the notes are
        // read again.
        cx.run_until_parked();
        assert!(!syncing(&ws, cx) && ws.read_with(cx, |ws, cx| ws.sh(cx).account_sync.error.is_some()), "{case}: it failed");
        crate::persistence::fail_saves_for_test(None);
        let brought = ws.read_with(cx, |ws, cx| ws.lib(cx).get(if real { id } else { other }).unwrap().blocks.last().unwrap().text.text.clone());
        assert_eq!(brought, format!("MARK{n}, from the iPhone"), "{case}: read again");

        // What waited is stored, as the app's next try does.
        ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| crate::persistence::save_changes(&mut sh.library)));
        let refused = real || typed == Some(true);
        let before = shown(&ws, id, cx);
        let start = if typed == Some(false) { "TYPED First." } else { "First." };
        let write = json!({ "id_or_slug": arg, "markdown": rich.replace("First.", start).replace("Second.", "Second, by the AI.") });
        let r = tried(&ws, turn, "write_note", write, cx);
        let after = shown(&ws, id, cx);
        if refused {
            assert_eq!(r.unwrap_err(), NOTE_CHANGED, "{case}");
            assert_eq!(after, before, "{case}");
            assert!(after.contains(if real { "MARK" } else { "TYPED" }), "{case}: {after}");
        } else {
            assert!(matches!(r, Ok(Outcome::Done(_))), "{case}: {r:?}");
            assert!(after.contains("Second, by the AI.") && after.starts_with(start), "{case}: {after}");
        }
        // One that ended since the reading stays; read finished and left
        // out, it goes.
        assert_eq!(after.contains(&format!("new{n}.m4a")), typed != Some(false), "{case}: {after}");
        assert!(after.contains("old.m4a"), "{case}: {after}");
        // By its id from the reading: refused only where it was typed in.
        let r = tried(&ws, turn, "replace_block", json!({ "id_or_slug": arg, "block": first, "markdown": "First, by the AI." }), cx);
        if typed == Some(true) {
            assert_eq!(r.unwrap_err(), BLOCK_CHANGED, "{case}");
        } else {
            assert!(matches!(r, Ok(Outcome::Done(_))), "{case}: {r:?}");
        }
    }
}

/// The same with this Mac's own hub, and a round that really stored what
/// the iPhone wrote and then failed.
#[gpui::test]
fn a_failed_round_with_the_hub_reads_the_note_again(cx: &mut TestAppContext) {
    let _h = held("ai-failed-round");
    let dir = crate::persistence::TestDir::new("ai-failed-round-hub");
    let (ws, cx) = open(cx);
    ai_journal::journal().entries.clear();
    ai_journal::as_at_launch();
    let phone = pair_phone(&ws, &dir, cx);
    let (id, uid) = note_from_phone(&phone, "SYNC TEST one", NOTE, &ws, cx);
    let (_, other) = note_from_phone(&phone, "SYNC TEST two", NOTE, &ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
    let sql = |sql: &str| crate::persistence::open().unwrap().execute_batch(sql).unwrap();
    for (real, to) in [(false, other), (true, uid)] {
        let (arg, turn) = (id.0.to_string(), ai_journal::new_turn());
        call(&ws, turn, "read_note", json!({ "id_or_slug": arg }), cx);
        let now = phone.engine.markdown(to.clone()).unwrap();
        phone.engine.set_markdown(to, now.replace("Third.", "Third. MARK")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        phone.sync();
        sql("CREATE TRIGGER no_cursor BEFORE INSERT ON meta WHEN NEW.key LIKE '%cursor%' BEGIN SELECT RAISE(ABORT, 'full'); END;");
        ws.update(cx, |ws, cx| ws.sync_with_phones(cx));
        cx.run_until_parked();
        sql("DROP TRIGGER no_cursor;");
        assert!(ws.read_with(cx, |ws, cx| ws.sh(cx).phone_hub.as_ref().unwrap().error.is_some()), "the round failed");
        let r = tried(&ws, turn, "write_note", json!({ "id_or_slug": arg, "markdown": BY_AI }), cx);
        let after = shown(&ws, id, cx);
        if real {
            assert_eq!(r.unwrap_err(), NOTE_CHANGED);
            assert!(after.contains("Third. MARK"), "{after}");
        } else {
            assert!(matches!(r, Ok(Outcome::Done(_))), "{r:?}");
            assert!(after.contains("Second, by the AI."), "{after}");
            mac_round(&ws, cx);
            phone.sync();
        }
    }
    stop_hub(&ws, cx);
}
