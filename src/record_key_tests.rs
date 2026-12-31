//! Start or Stop Recording (the owner, on 1019: "adding a shortcut for
//! recording"): ⌘R, or the older ⌃⌘R, starts a recording in the open note at the caret, as
//! "/" › Audio recording does, and stops the one that runs; in the note
//! and in the right panel, not in a field elsewhere. The recorder is the
//! tests' stand-in, never the microphone.

use crate::app::Workspace;
use crate::recording::tests::{B, click, crash, deny, edit, flush, guard, note, notice, open, start, stop};
use gpui::{Entity, Focusable, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Pos, RichText, Sel};

fn running(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<BlockId> {
    ws.read_with(cx, |ws, cx| ws.recording_in(ws.current, cx))
}

fn kinds(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(BlockId, bool)> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().map(|b| (b.id, matches!(b.kind, BlockKind::Audio { .. }))).collect())
}

/// The caret in `block`, the note with the keys.
fn caret_in(ws: &Entity<Workspace>, block: BlockId, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| ed.core.sel = Some(Sel::caret(Pos { block, offset: 0 }))));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("cmd-r");
    cx.run_until_parked();
}

/// In an empty paragraph: it becomes the recording; ⌘R again stops it. The older
/// ⌃⌘R does the same, and each stops what the other started.
#[gpui::test]
fn the_key_starts_a_recording_at_the_caret_and_stops_it(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-toggle");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST record key", cx);
    caret_in(&ws, B, cx);
    press(cx);
    assert_eq!(running(&ws, cx), Some(B), "the empty paragraph is the recording");
    press(cx);
    assert_eq!(running(&ws, cx), None, "stopped");
    let kept = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().find(|b| b.id == B).map(|b| b.kind.clone()));
    assert!(matches!(kept, Some(BlockKind::Audio { ref src, .. }) if !src.is_empty()), "a recording kept: {kept:?}");
    for (start, stop) in [("ctrl-cmd-r", "ctrl-cmd-r"), ("ctrl-cmd-r", "cmd-r"), ("cmd-r", "ctrl-cmd-r")] {
        caret_in(&ws, BlockId(500), cx);
        cx.simulate_keystrokes(start);
        cx.run_until_parked();
        assert!(running(&ws, cx).is_some(), "{start} starts one");
        cx.simulate_keystrokes(stop);
        cx.run_until_parked();
        assert_eq!(running(&ws, cx), None, "{stop} stops it");
    }
}

/// ⌘R is only this command's, in every place keys are bound.
#[gpui::test]
fn no_other_command_has_the_key(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-free");
    let (_ws, cx) = open(cx);
    let r = gpui::Keystroke::parse("cmd-r").unwrap();
    let on_it: Vec<&str> = cx.update(|_, cx| cx.key_bindings().borrow().bindings().filter(|b| *b.keystrokes()[0].inner() == r).map(|b| b.action().name()).collect());
    assert_eq!(on_it, ["recording::ToggleRecording"]);
}

/// In a paragraph with text: the recording goes in after it.
#[gpui::test]
fn after_text_the_recording_goes_in_below(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-after");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST record key after", cx);
    caret_in(&ws, BlockId(500), cx);
    press(cx);
    let k = kinds(&ws, cx);
    assert_eq!(k.len(), 3, "{k:?}");
    assert_eq!((k[0].0, k[1].1, k[2].0), (BlockId(500), true, B), "after the text, before the rest");
    assert_eq!(running(&ws, cx), Some(k[1].0));
    press(cx);
    assert_eq!(running(&ws, cx), None);
}

/// With the keys in the right panel: the open note gets it.
#[gpui::test]
fn it_works_from_the_right_panel(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-right");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST record key panel", cx);
    caret_in(&ws, B, cx);
    ws.update_in(cx, |ws, window, cx| ws.give_panel_keys(crate::app::PanelKeys::Subtree, window, cx));
    cx.run_until_parked();
    press(cx);
    assert_eq!(running(&ws, cx), Some(B));
    press(cx);
    assert_eq!(running(&ws, cx), None);
}

/// In a field elsewhere (Settings' search): nothing.
#[gpui::test]
fn a_field_elsewhere_gets_nothing(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-field");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST record key field", cx);
    caret_in(&ws, B, cx);
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::Shortcuts), window, cx));
    cx.run_until_parked();
    let field = ws.read_with(cx, |ws, _| crate::settings_overlay::SettingsHost::settings(ws).shortcuts_field.clone());
    cx.update(|window, cx| {
        let f = field.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cx.run_until_parked();
    let before = kinds(&ws, cx);
    press(cx);
    assert_eq!(running(&ws, cx), None);
    assert_eq!(kinds(&ws, cx), before, "the note as it was");
}

/// A running recording stops from anywhere: with the keys in a field
/// (Settings' search), ⌘R stops it.
#[gpui::test]
fn it_stops_from_a_field_too(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-stop-field");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST record key stop", cx);
    caret_in(&ws, B, cx);
    press(cx);
    assert_eq!(running(&ws, cx), Some(B));
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::Shortcuts), window, cx));
    cx.run_until_parked();
    let field = ws.read_with(cx, |ws, _| crate::settings_overlay::SettingsHost::settings(ws).shortcuts_field.clone());
    cx.update(|window, cx| {
        let f = field.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cx.run_until_parked();
    press(cx);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.sh(cx).recording.is_some()), false, "stopped from the field");
}

/// On the Shortcuts page and in the Edit menu, with ⌘R first.
#[gpui::test]
fn it_is_listed_with_its_key(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-listed");
    let (_ws, cx) = open(cx);
    cx.update(|_, cx| crate::app_menu(cx));
    let rows = cx.update(|_, cx| crate::shortcuts::rows(cx));
    let row = rows.iter().find(|r| r.name == "Start or stop recording").expect("on the page");
    assert_eq!(row.keys, ["\u{2318}R", "\u{2303}\u{2318}R"]);
    assert_eq!(cx.update(|_, cx| crate::shortcuts::key_of(&crate::recording::ToggleRecording, cx)).as_deref(), Some("\u{2318}R"), "the one shown beside it");
    assert_eq!(row.group, crate::shortcuts::Group::Editor);
    let menu = cx.update(|_, cx| cx.key_bindings().borrow().bindings_for_action(&crate::recording::ToggleRecording).map(|b| b.keystrokes()[0].inner().unparse(gpui::OperatingSystem::Mac)).collect::<Vec<_>>());
    assert_eq!(menu, ["cmd-r", "ctrl-cmd-r"]);
}

/// With the caret in a child block (inside a callout): the recording
/// goes in after that top-level block, not at the note's end.
#[gpui::test]
fn in_a_child_block_it_goes_after_its_top_block(cx: &mut gpui::TestAppContext) {
    let _g = guard("key-child");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST record key child", cx);
    let child = BlockId(777);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let mut c = learning_skills_core::Block::new(child, BlockKind::Text);
            c.text = learning_skills_core::RichText::plain("inside");
            ed.core.doc.blocks[0].kind = BlockKind::Callout;
            ed.core.doc.blocks[0].children.push(c);
        })
    });
    caret_in(&ws, child, cx);
    press(cx);
    let k = kinds(&ws, cx);
    assert_eq!(k.len(), 3, "{k:?}");
    assert!(k[1].1, "right after the callout: {k:?}");
    assert_eq!(k[2].0, B, "the rest after it");
    press(cx);
    assert_eq!(running(&ws, cx), None);
}

// ---- One recording after another in a note: tries of one block ----

/// The recordings' names, of the note shown; a running one has none.
fn names(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Audio { .. })).map(|b| b.text.text.clone()).collect())
}

/// What a try is of, and its number; panics for a name that's no try's.
fn parts(name: &str) -> (&str, u32) {
    let (idea, n) = name.rsplit_once(" \u{b7} try ").unwrap_or_else(|| panic!("no try: {name:?}"));
    (idea, n.parse().unwrap())
}

/// Recorded from the key, with the caret where it is; its block.
fn take(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> BlockId {
    press(cx);
    let b = running(ws, cx).expect("it records");
    press(cx);
    assert_eq!(running(ws, cx), None);
    b
}

fn drawn(what: &str, b: BlockId, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(crate::clip::tests::sel(what, b)).is_some()
}

/// A finished recording called `name`, from before, above the empty
/// paragraph `B`.
fn old_one(ws: &Entity<Workspace>, name: &str, cx: &mut VisualTestContext) -> BlockId {
    let dir = crate::persistence::app_dir().join("audio");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("old.m4a"), b"SYNC TEST").unwrap();
    let mut b = Block::new(BlockId(600), BlockKind::Audio { src: "old.m4a".into(), duration_s: 3. });
    b.text = RichText::plain(name);
    edit(ws, cx, |core| {
        core.doc.blocks.insert(1, b);
        core.touch();
    });
    flush(ws, cx);
    BlockId(600)
}

fn on_disk(n: DocId) -> Vec<Block> {
    crate::persistence::open_library().unwrap().get(n).unwrap().blocks.clone()
}

/// The first is try 1, drawn as tries are; again right after it, the caret
/// on the empty line below: try 2 and 3 of the same block.
#[gpui::test]
fn again_right_after_is_the_next_try(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-tries");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST tries", cx);
    caret_in(&ws, B, cx);
    let one = take(&ws, cx);
    let first = names(&ws, cx);
    assert_eq!((first.len(), parts(&first[0]).1), (1, 1), "{first:?}");
    assert!(first[0].starts_with("Recording, "), "{first:?}");
    assert!(drawn("tries", one, cx) && drawn("try", one, cx) && drawn("audio-another", one, cx) && !drawn("audio-pill", one, cx));
    assert!(!drawn("try-at", one, cx) && !drawn("tries-both", one, cx), "no place in a video, nothing to compare");
    let number = cx.debug_bounds(crate::clip::tests::sel("try", one)).unwrap();
    assert_eq!(number.size.height, gpui::px(24.), "its box, the video window's");
    let (two, three) = (take(&ws, cx), take(&ws, cx));
    let all = names(&ws, cx);
    let idea = parts(&first[0]).0;
    assert_eq!(all.iter().map(|n| parts(n)).collect::<Vec<_>>(), [(idea, 1), (idea, 2), (idea, 3)]);
    assert!(drawn("tries", one, cx) && !drawn("tries", two, cx) && !drawn("tries", three, cx), "one block");
    flush(&ws, cx);
    let kept = on_disk(n);
    assert_eq!(kept.iter().filter(|b| matches!(b.kind, BlockKind::Audio { .. })).map(|b| b.text.text.clone()).collect::<Vec<_>>(), all);
    // "/" › Audio recording on that line does the same.
    let below = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel.unwrap().caret.block);
    start(&ws, below, cx);
    click(stop(below), cx);
    assert_eq!(parts(&names(&ws, cx)[3]), (idea, 4));
}

/// The caret on any of the tries: the next goes after the last of them.
#[gpui::test]
fn on_a_try_the_next_goes_after_the_last(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-on-try");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST tries", cx);
    caret_in(&ws, B, cx);
    let one = take(&ws, cx);
    take(&ws, cx);
    caret_in(&ws, one, cx);
    let three = take(&ws, cx);
    let all = names(&ws, cx);
    assert_eq!(all.iter().map(|n| parts(n).1).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(kinds(&ws, cx)[3].0, three);
    assert!(drawn("tries", one, cx) && !drawn("tries", three, cx));
}

/// Anywhere else it's a block of its own, also in the same minute: in
/// another empty line, after words right below the recording, and without
/// a caret.
#[gpui::test]
fn elsewhere_it_is_a_new_block(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-elsewhere");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST tries", cx);
    edit(&ws, cx, |core| {
        for (id, words) in [(901, "words"), (902, ""), (903, "")] {
            let mut b = Block::new(BlockId(id), BlockKind::Text);
            b.text = RichText::plain(words);
            core.doc.blocks.push(b);
        }
        core.touch();
    });
    caret_in(&ws, B, cx);
    let one = take(&ws, cx);
    // The caret put in the words right below.
    caret_away_and_in(&ws, BlockId(901), cx);
    let two = take(&ws, cx);
    caret_in(&ws, BlockId(903), cx);
    let three = take(&ws, cx);
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| ed.core.sel = None));
    edit(&ws, cx, |core| {
        // The last recording is the note's last block.
        let i = core.doc.blocks.iter().position(|b| b.id == three).unwrap();
        core.doc.blocks.truncate(i + 1);
        core.touch();
    });
    let four = take(&ws, cx);
    let all = names(&ws, cx);
    let ideas: std::collections::HashSet<_> = all.iter().map(|n| parts(n).0).collect();
    assert_eq!((all.len(), ideas.len()), (4, 4), "each its own name: {all:?}");
    assert!(all.iter().all(|n| parts(n).1 == 1), "{all:?}");
    for b in [one, two, three, four] {
        assert!(drawn("tries", b, cx), "{b:?}");
    }
}

/// The caret somewhere else for a frame, and then in `block`.
fn caret_away_and_in(ws: &Entity<Workspace>, block: BlockId, cx: &mut VisualTestContext) {
    for b in [BlockId(500), block] {
        edit(ws, cx, |core| core.set_sel(Sel::caret(Pos { block: b, offset: 0 })));
    }
}

/// A note with words right below `B`; the caret in `B`.
fn words_below(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> DocId {
    let n = note(ws, "SYNC TEST tries", cx);
    edit(ws, cx, |core| {
        let mut b = Block::new(BlockId(901), BlockKind::Text);
        b.text = RichText::plain("words");
        core.doc.blocks.push(b);
        core.touch();
    });
    flush(ws, cx);
    caret_in(ws, B, cx);
    n
}

fn numbers(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<u32> {
    names(ws, cx).iter().map(|n| parts(n).1).collect()
}

/// Right after a recording the next is its next try, also with words
/// below it, where the caret is left.
#[gpui::test]
fn again_with_words_below_is_the_next_try(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-words");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    let one = take(&ws, cx);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel.unwrap().caret.block), BlockId(901), "in the words");
    // Saved and drawn meanwhile.
    flush(&ws, cx);
    ws.update(cx, |ws, cx| ws.editor.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
    let (two, three) = (take(&ws, cx), take(&ws, cx));
    assert_eq!(numbers(&ws, cx), [1, 2, 3]);
    assert_eq!(kinds(&ws, cx).iter().map(|k| k.0).collect::<Vec<_>>(), [BlockId(500), one, two, three, BlockId(901)]);
    assert!(drawn("tries", one, cx) && !drawn("tries", three, cx));
}

/// Typed, or the caret moved (also back to where it was): a new block.
#[gpui::test]
fn typing_or_moving_in_between_starts_a_new_block(cx: &mut gpui::TestAppContext) {
    for typed in [true, false] {
        let mut app = cx.clone();
        let _g = guard(if typed { "note-typed" } else { "note-moved" });
        let (ws, cx) = open(&mut app);
        words_below(&ws, cx);
        take(&ws, cx);
        if typed {
            cx.simulate_input("x");
        } else {
            cx.simulate_keystrokes("right");
            cx.simulate_keystrokes("left");
        }
        cx.run_until_parked();
        take(&ws, cx);
        assert_eq!(numbers(&ws, cx), [1, 1], "typed: {typed}");
    }
}

/// Another note opened and this one again: a new block. Nor does the other
/// note's recording go with this one's.
#[gpui::test]
fn switching_notes_in_between_starts_a_new_block(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-switched");
    let (ws, cx) = open(cx);
    let n = words_below(&ws, cx);
    take(&ws, cx);
    words_below(&ws, cx);
    take(&ws, cx);
    assert_eq!(numbers(&ws, cx), [1]);
    ws.update_in(cx, |ws, window, cx| ws.open(n, window, cx));
    cx.run_until_parked();
    caret_in(&ws, BlockId(901), cx);
    take(&ws, cx);
    assert_eq!(numbers(&ws, cx), [1, 1]);
}

/// Another pane gets the keys, and this one again: a new block, though
/// the caret never moved here.
#[gpui::test]
fn another_pane_in_between_starts_a_new_block(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-pane");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    take(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        let other = ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST other", None).unwrap());
        ws.split_with(other, crate::app::panes::Side::Right, window, cx);
        assert_eq!(ws.current, Some(other));
        ws.focus_pane(0, window, cx);
    });
    cx.run_until_parked();
    take(&ws, cx);
    assert_eq!(numbers(&ws, cx), [1, 1]);
}

/// A recording from the video window has just ended, under its link: one
/// made here, in words elsewhere, is a new block.
#[gpui::test]
fn after_the_video_windows_it_is_a_new_block(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-after-video");
    let (ws, cx) = open(cx);
    let n = words_below(&ws, cx);
    caret_in(&ws, BlockId(901), cx);
    ws.update(cx, |ws, cx| ws.record_under(n, Some(BlockId(500)), 42, &[], cx)).unwrap();
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.end_recording(cx));
    cx.run_until_parked();
    take(&ws, cx);
    let all = names(&ws, cx);
    assert!(all.len() == 2 && all[0].starts_with("Practice, ") && all[1].starts_with("Recording, "), "{all:?}");
    assert_eq!(numbers(&ws, cx), [1, 1]);
}

/// The last try deleted while it runs, the caret on the first one: the
/// next is after the ones left, not between them.
#[gpui::test]
fn after_a_deleted_try_the_next_goes_last(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-deleted");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    let one = take(&ws, cx);
    take(&ws, cx);
    press(cx);
    let three = running(&ws, cx).unwrap();
    edit(&ws, cx, |c| {
        c.checkpoint();
        c.doc.blocks.retain(|b| b.id != three);
        c.set_sel(Sel::caret(Pos { block: one, offset: 0 }));
        c.touch();
    });
    assert_eq!(running(&ws, cx), None);
    take(&ws, cx);
    assert_eq!(numbers(&ws, cx), [1, 2, 3]);
}

/// A recording from before is as it was, on it and right below it; its own
/// Record Another Try still makes it try 1.
#[gpui::test]
fn an_old_recording_stays_as_it_is(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-old");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST tries", cx);
    let old = old_one(&ws, "Rivers", cx);
    let was = on_disk(n)[1].clone();
    for at in [old, B] {
        caret_in(&ws, at, cx);
        take(&ws, cx);
    }
    flush(&ws, cx);
    assert_eq!(on_disk(n)[1], was);
    assert!(drawn("audio-pill", old, cx));
    click(crate::clip::tests::sel("audio-another", old), cx);
    press(cx);
    assert_eq!(names(&ws, cx)[..2], ["Rivers \u{b7} try 1", "Rivers \u{b7} try 2"]);
}

/// On one from the video window: that session's next try, as Record
/// Another Try there makes it, without a time in the video.
#[gpui::test]
fn on_a_practice_sessions_try(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-session");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST tries", cx);
    let old = old_one(&ws, "Practice \u{b7} 0:20 \u{b7} try 1", cx);
    caret_in(&ws, old, cx);
    let two = take(&ws, cx);
    assert_eq!(names(&ws, cx), ["Practice \u{b7} 0:20 \u{b7} try 1", "Practice \u{b7} try 2"]);
    assert!(drawn("tries", old, cx) && !drawn("try-at", two, cx));
}

/// The next try can't start: the ones there are as they were, and the one
/// after it is try 2.
#[gpui::test]
fn a_try_that_cant_start_changes_none(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-fails");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST tries", cx);
    caret_in(&ws, B, cx);
    take(&ws, cx);
    let (was, blocks) = (names(&ws, cx), kinds(&ws, cx));
    deny();
    press(cx);
    assert_eq!(running(&ws, cx), None);
    assert!(notice(&ws, cx).contains("couldn\u{2019}t start"));
    assert_eq!((names(&ws, cx), kinds(&ws, cx)), (was, blocks));
}

/// Its block deleted while it runs: it stops and is kept, the others stay.
/// Another note opened meanwhile: it ends in its own, as its next try.
#[gpui::test]
fn a_try_whose_block_or_note_goes(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-gone");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST tries", cx);
    caret_in(&ws, B, cx);
    take(&ws, cx);
    let was = names(&ws, cx);
    press(cx);
    let two = running(&ws, cx).unwrap();
    edit(&ws, cx, |c| {
        c.checkpoint();
        c.doc.blocks.retain(|b| b.id != two);
        c.touch();
    });
    assert_eq!(running(&ws, cx), None);
    assert!(notice(&ws, cx).contains("kept as"));
    assert_eq!(names(&ws, cx), was);
    caret_in(&ws, B, cx);
    press(cx);
    assert!(running(&ws, cx).is_some());
    note(&ws, "SYNC TEST other", cx);
    ws.update(cx, |ws, cx| ws.end_recording(cx));
    cx.run_until_parked();
    let kept: Vec<_> = on_disk(n).into_iter().filter(|b| matches!(b.kind, BlockKind::Audio { .. })).map(|b| b.text.text).collect();
    assert_eq!((kept.len(), &kept[0], parts(&kept[1])), (2, &was[0], (parts(&was[0]).0, 2)));
}

/// One undo step for each: the last try goes, the one before stays; redo
/// brings it back, finished.
#[gpui::test]
fn undo_takes_the_last_try_only(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-undo");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST tries", cx);
    caret_in(&ws, B, cx);
    take(&ws, cx);
    take(&ws, cx);
    let both = names(&ws, cx);
    assert_eq!(both.len(), 2);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(names(&ws, cx), both[..1]);
    cx.simulate_keystrokes("cmd-shift-z");
    assert_eq!(names(&ws, cx), both);
    cx.simulate_keystrokes("cmd-z cmd-z");
    assert_eq!(names(&ws, cx), [""; 0]);
}

/// The app crashes while the second runs: the next launch has it as try 2.
#[gpui::test]
fn a_cut_off_second_try_is_try_two(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-crash");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST tries", cx);
    caret_in(&ws, B, cx);
    take(&ws, cx);
    let idea = names(&ws, cx)[0].clone();
    press(cx);
    crash(ws, b"SYNC TEST", cx);
    crate::recording::recover(&mut crate::persistence::open_library().unwrap());
    let kept = on_disk(n);
    assert_eq!(parts(&kept[2].text.text), (parts(&idea).0, 2));
    assert_eq!(crate::tries::group_at(&kept, 1, None), Some(1..3));
}

/// While it runs it's the next try in its block at once, with the video
/// window's look; the note still has only the empty recording.
#[gpui::test]
fn the_one_that_runs_is_drawn_in_its_block(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-coming");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST coming", cx);
    caret_in(&ws, B, cx);
    let is_empty = |ws: &Entity<Workspace>, b: BlockId, cx: &mut VisualTestContext| {
        flush(ws, cx);
        let kept = on_disk(n).into_iter().find(|x| x.id == b).unwrap();
        kept.kind.is_recording() && kept.text.text.is_empty()
    };
    // The first of a new block.
    press(cx);
    let one = running(&ws, cx).unwrap();
    for what in ["tries", "try-coming", "audio-live", "audio-said", "audio-stop", "audio-ground", "audio-name"] {
        assert!(drawn(what, one, cx), "{what}");
    }
    assert!(!drawn("audio-another", one, cx) && !drawn("audio-play", one, cx) && !drawn("audio-pill", one, cx));
    assert!(is_empty(&ws, one, cx));
    press(cx);
    assert!(drawn("try", one, cx) && !drawn("try-coming", one, cx) && !drawn("audio-ground", one, cx));
    // The next, each way it's started: in the same block.
    for (way, k) in [("key", 2), ("another", 3), ("menu", 4)] {
        match way {
            "key" => press(cx),
            "another" => click(crate::clip::tests::sel("audio-another", ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[k - 1].id)), cx),
            _ => {
                let below = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.last().unwrap().id);
                start(&ws, below, cx);
            }
        }
        let new = running(&ws, cx).unwrap_or_else(|| panic!("{way}"));
        assert!(drawn("try", one, cx) && drawn("try-coming", new, cx) && !drawn("tries", new, cx), "{way}: in the block");
        let block = cx.debug_bounds(crate::clip::tests::sel("tries", one)).unwrap();
        for what in ["try-coming", "audio-live", "audio-said", "audio-stop"] {
            let b = cx.debug_bounds(crate::clip::tests::sel(what, new)).unwrap();
            assert!(b.top() >= block.top() && b.bottom() <= block.bottom() && b.right() <= block.right(), "{way} {what}: {b:?} in {block:?}");
        }
        let (end, time) = (cx.debug_bounds(crate::clip::tests::sel("audio-stop", new)).unwrap(), cx.debug_bounds(crate::clip::tests::sel("audio-time", new)).unwrap());
        assert!((end.right() - time.right()).abs() < gpui::px(1.), "Stop is at the edge: {end:?}, {time:?}");
        assert!(is_empty(&ws, new, cx), "{way}");
        click(stop(new), cx);
        assert_eq!((running(&ws, cx), names(&ws, cx).len()), (None, k), "{way}");
    }
    assert_eq!(numbers(&ws, cx), [1, 2, 3, 4]);
}

/// Its block's idea renamed while it runs: still one block. And one
/// elsewhere is one of its own.
#[gpui::test]
fn it_stays_in_its_block_when_thats_renamed(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-coming-renamed");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    let one = take(&ws, cx);
    press(cx);
    let two = running(&ws, cx).unwrap();
    edit(&ws, cx, |core| {
        core.doc.blocks.iter_mut().find(|b| b.id == one).unwrap().text = RichText::plain("Rivers \u{b7} try 1");
        core.touch();
    });
    assert!(drawn("tries", one, cx) && !drawn("tries", two, cx));
    press(cx);
    let all = names(&ws, cx);
    assert_eq!(all, ["Rivers \u{b7} try 1", "Rivers \u{b7} try 2"]);
    caret_away_and_in(&ws, BlockId(901), cx);
    press(cx);
    let three = running(&ws, cx).unwrap();
    assert!(drawn("tries", one, cx) && drawn("tries", three, cx) && drawn("audio-ground", three, cx), "two blocks");
    press(cx);
}

/// A number pressed while the next one records: that's finished and kept
/// first, and then the try plays, as in the video window.
#[gpui::test]
fn a_number_finishes_the_one_that_runs(cx: &mut gpui::TestAppContext) {
    let _g = guard("note-coming-number");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    let one = take(&ws, cx);
    press(cx);
    assert!(running(&ws, cx).is_some());
    // The caret in the block: it goes with the one shown.
    caret_in(&ws, one, cx);
    let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (s, ed) = (said.clone(), ws.read_with(cx, |ws, _| ws.editor.clone()));
    let _sub = cx.update(|_, cx| cx.subscribe(&ed, move |_, ev: &crate::editor::EditorEvent, _| {
        use crate::editor::render::AudioAction as A;
        match ev {
            crate::editor::EditorEvent::Audio(A::StopRecording(_)) => s.borrow_mut().push("stop"),
            crate::editor::EditorEvent::Audio(A::Play(_)) => s.borrow_mut().push("play"),
            _ => {}
        }
    }));
    click(crate::clip::tests::sel("try", one), cx);
    assert_eq!(*said.borrow(), ["stop", "play"]);
    assert_eq!((running(&ws, cx), numbers(&ws, cx)), (None, vec![1, 2]));
    assert_eq!(crate::clip::tests::sounding().len(), 1);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).seen_as(one)), one, "it's the one shown");
}

/// The live waveform is drawn ten times a second, and only where it's on
/// screen; elsewhere once a second, as ever.
#[gpui::test]
fn the_live_waveform_costs_nothing_out_of_sight(cx: &mut gpui::TestAppContext) {
    use crate::recording::tests::LEVEL;
    let _g = guard("note-coming-cost");
    let (ws, cx) = open(cx);
    let n = words_below(&ws, cx);
    edit(&ws, cx, |core| {
        for i in 0..200 {
            let mut b = Block::new(BlockId(2000 + i), BlockKind::Text);
            b.text = RichText::plain("SYNC TEST");
            core.doc.blocks.push(b);
        }
        core.touch();
    });
    LEVEL.set(Some(-20.));
    press(cx);
    let b = running(&ws, cx).unwrap();
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let c = count.clone();
    let _sub = cx.update(|_, cx| cx.observe(&ws, move |_, _| c.set(c.get() + 1)));
    let mut in_5_s = |cx: &mut VisualTestContext| {
        count.set(0);
        crate::clip::tests::wait(5., cx);
        count.get()
    };
    let seen = in_5_s(cx);
    assert!((40..=60).contains(&seen), "on screen: {seen}");
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| {
        ed.list.scroll_to(gpui::ListOffset { item_ix: 150, offset_in_item: gpui::px(0.) });
        cx.notify();
    }));
    cx.run_until_parked();
    assert!(!drawn("audio-live", b, cx));
    let away = in_5_s(cx);
    assert!(away <= 9, "scrolled away: {away}");
    ws.update_in(cx, |ws, window, cx| {
        let other = ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST other", None).unwrap());
        ws.open(other, window, cx);
    });
    cx.run_until_parked();
    let elsewhere = in_5_s(cx);
    assert!(elsewhere <= 9, "in another note: {elsewhere}");
    // Back there, with all that was heard meanwhile.
    ws.update_in(cx, |ws, window, cx| ws.open(n, window, cx));
    cx.run_until_parked();
    let bars = ws.read_with(cx, |ws, cx| ws.editor.read(cx).coming.as_ref().unwrap().live.bars.len());
    assert!((140..=160).contains(&bars), "{bars}");
    LEVEL.set(None);
}

/// Record Again has the look too: a try's own number, a plain one's none.
#[gpui::test]
fn record_again_has_the_look(cx: &mut gpui::TestAppContext) {
    use crate::editor::render::AudioAction;
    let _g = guard("note-coming-again");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST again", cx);
    let old = old_one(&ws, "Rivers", cx);
    caret_in(&ws, B, cx);
    let one = take(&ws, cx);
    for (b, tried) in [(old, false), (one, true)] {
        ws.update(cx, |ws, cx| ws.audio_action(&AudioAction::RecordAgain(b), cx));
        cx.run_until_parked();
        assert_eq!(running(&ws, cx), Some(b));
        assert!(drawn("audio-live", b, cx) && drawn("audio-said", b, cx) && drawn("audio-stop", b, cx));
        assert_eq!(drawn("try-coming", b, cx), tried);
        click(stop(b), cx);
        assert_eq!(running(&ws, cx), None);
    }
    assert!(drawn("audio-pill", old, cx) && names(&ws, cx)[0] == "Rivers", "an old recording is as it was");
}

/// Record Again on the middle one of three: one block still, its number
/// red in its place; only Stop ends it, and the others keep their menu.
#[gpui::test]
fn record_again_in_the_middle_stays_one_block(cx: &mut gpui::TestAppContext) {
    use crate::clip::tests::{sel, sounding};
    use crate::editor::render::AudioAction;
    let _g = guard("note-again-middle");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    let (one, two, three) = (take(&ws, cx), take(&ws, cx), take(&ws, cx));
    ws.update(cx, |ws, cx| ws.audio_action(&AudioAction::RecordAgain(two), cx));
    cx.run_until_parked();
    assert_eq!(running(&ws, cx), Some(two));
    assert!(drawn("tries", one, cx) && !drawn("tries", two, cx) && !drawn("tries", three, cx), "one block");
    let x = |what: &str, b: BlockId, cx: &mut VisualTestContext| cx.debug_bounds(sel(what, b)).unwrap().left();
    assert!(x("try", one, cx) < x("try-coming", two, cx) && x("try-coming", two, cx) < x("try", three, cx));
    click(sel("try", three), cx);
    assert_eq!((running(&ws, cx), sounding().len()), (Some(two), 0), "a number doesn't end it");
    assert!(notice(&ws, cx).contains("Stop that recording first"));
    let at = cx.debug_bounds(sel("try", three)).unwrap().center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("ctx-clip-rename").is_some() && cx.debug_bounds("ctx-clip-stop").is_none());
    click("ctx-clip-play", cx);
    assert_eq!((running(&ws, cx), sounding().len()), (Some(two), 0), "nor does its menu play it into the recording");
    cx.simulate_keystrokes("escape");
    click(stop(two), cx);
    assert_eq!((running(&ws, cx), numbers(&ws, cx)), (None, vec![1, 2, 3]));
    // The last one again, and Backspace below it: selected first.
    ws.update(cx, |ws, cx| ws.audio_action(&AudioAction::RecordAgain(three), cx));
    cx.run_until_parked();
    caret_in(&ws, BlockId(901), cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!((running(&ws, cx), numbers(&ws, cx)), (Some(three), vec![1, 2, 3]), "not gone in one press");
    click(stop(three), cx);
}

/// What typing and scrolling cost in a long note, without and with a
/// recording whose waveform runs on screen, and what one step of that
/// waveform costs. Run by hand: `cargo test … the_live_waveforms_speed --
/// --ignored --nocapture`.
#[gpui::test]
#[ignore = "a measurement, run by hand"]
fn the_live_waveforms_speed(cx: &mut gpui::TestAppContext) {
    use crate::recording::tests::LEVEL;
    use std::time::Instant;
    let _g = guard("note-coming-speed");
    let (ws, cx) = open(cx);
    words_below(&ws, cx);
    edit(&ws, cx, |core| {
        for i in 0..1000 {
            let mut b = Block::new(BlockId(2000 + i), BlockKind::Text);
            b.text = RichText::plain("SYNC TEST words of a line that is long enough to look like one in a note. ".repeat(3));
            core.doc.blocks.push(b);
        }
        core.touch();
    });
    flush(&ws, cx);
    let measure = |what: &str, cx: &mut VisualTestContext| {
        caret_in(&ws, BlockId(901), cx);
        for round in 0..2 {
            let (t, n) = (Instant::now(), 60);
            for _ in 0..n {
                cx.simulate_input("a");
                cx.run_until_parked();
            }
            let key = t.elapsed() / n;
            let t = Instant::now();
            for i in 0..n {
                ws.update(cx, |ws, cx| {
                    ws.editor.update(cx, |ed, cx| {
                        ed.list.scroll_by(gpui::px(if i < n / 2 { 4. } else { -4. }));
                        cx.notify();
                    })
                });
                cx.run_until_parked();
            }
            println!("{what}, round {round}: a key {key:?}, a scrolled frame {:?}", t.elapsed() / n);
        }
    };
    measure("nothing runs", cx);
    LEVEL.set(Some(-20.));
    caret_in(&ws, B, cx);
    press(cx);
    let b = running(&ws, cx).unwrap();
    crate::clip::tests::wait(20., cx);
    assert!(drawn("audio-live", b, cx));
    measure("it records", cx);
    let t = Instant::now();
    crate::clip::tests::wait(10., cx);
    println!("the waveform alone: {:?} of work a second", t.elapsed() / 10);
    LEVEL.set(None);
}
