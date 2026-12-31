//! Many pictures at once, in a window: stored in the background, put in
//! together where they were pasted, in that note, whatever he did since.

use crate::app::Workspace;
use crate::editor::EditorEvent;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::editor::{Pos, Sel};
use learning_skills_core::{BlockKind, DocId};
use std::path::PathBuf;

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

/// `n` small PNGs outside the library, `sync-test-<from + i>.png`.
fn files(dir: &crate::persistence::TestDir, from: usize, n: usize) -> Vec<PathBuf> {
    let d = dir.0.join("from-finder");
    std::fs::create_dir_all(&d).unwrap();
    (from..from + n)
        .map(|i| {
            let p = d.join(format!("sync-test-{i}.png"));
            image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).save(&p).unwrap();
            p
        })
        .collect()
}

/// The open note's first block: its text set, the caret at its end.
fn caret_in_first(ws: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let block = ed.core.doc.blocks[0].id;
            ed.core.sel = Some(Sel::caret(Pos { block, offset: 0 }));
            ed.core.insert(text);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// Pasted in the open note's editor, at its caret (as ⌘V or the picker
/// does), and not yet stored: nothing has run.
fn paste(ws: &Entity<Workspace>, cx: &mut VisualTestContext, paths: Vec<PathBuf>) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let (place, rev) = (ed.core.place_for(None), ed.core.revision());
            cx.emit(EditorEvent::StorePictures { paths, place, rev });
        })
    });
}

/// Each picture of note `id` in the library, by its stored name's end.
fn pictures_in(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) -> Vec<String> {
    ws.read_with(cx, |ws, cx| {
        ws.lib(cx).get(id).map_or(Vec::new(), |d| {
            d.blocks
                .iter()
                .filter_map(|b| match &b.kind {
                    BlockKind::Image { src, .. } => Some(src.split('-').skip(1).collect::<Vec<_>>().join("-")),
                    _ => None,
                })
                .collect()
        })
    })
}

fn other_note(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId) {
    ws.read_with(cx, |ws, cx| {
        let first = ws.current.expect("a note");
        let lib = ws.lib(cx);
        let other = lib.children(first).first().copied().or_else(|| lib.roots().iter().copied().find(|&r| r != first));
        (first, other.expect("a second note"))
    })
}

fn names(from: usize, n: usize) -> Vec<String> {
    (from..from + n).map(|i| format!("sync-test-{i}.png")).collect()
}

#[gpui::test]
fn they_go_in_together_in_order_after_his_typing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-order");
    let (ws, cx) = open(cx);
    let (note, _) = other_note(&ws, cx);
    caret_in_first(&ws, cx, "SYNC TEST ");
    let assets = crate::persistence::assets_dir();
    let stored = |a: &std::path::Path| std::fs::read_dir(a).map_or(0, |d| d.count());
    let had = stored(&assets);
    paste(&ws, cx, files(&dir, 0, 3));
    // The paste itself stores nothing and puts nothing in: that's later.
    assert_eq!((stored(&assets), pictures_in(&ws, cx, note).len()), (had, 0));
    // He types before they're stored.
    caret_in_first(&ws, cx, "more ");
    cx.run_until_parked();
    assert_eq!(stored(&assets), had + 3);
    let blocks = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone());
    assert_eq!(blocks[0].text.text.split("SYNC TEST").next(), Some("more "), "his typing kept");
    let kinds: Vec<bool> = blocks.iter().take(4).map(|b| matches!(b.kind, BlockKind::Image { .. })).collect();
    assert_eq!(kinds, [false, true, true, true], "right after the block he pasted in");
    assert_eq!(pictures_in(&ws, cx, note), names(0, 3), "in their order, saved");
    let sel = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel.map(|s| s.caret.block));
    assert_eq!(sel, Some(blocks[0].id), "his caret stays where he typed");
    // One ⌘Z takes all three out.
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| assert!(ed.core.undo())));
    let left = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Image { .. })).count());
    assert_eq!(left, 0);
}

#[gpui::test]
fn untouched_the_caret_goes_after_them_as_a_paste(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-caret");
    let (ws, cx) = open(cx);
    caret_in_first(&ws, cx, "SYNC TEST ");
    paste(&ws, cx, files(&dir, 0, 2));
    cx.run_until_parked();
    let (sel, blocks) = ws.read_with(cx, |ws, cx| {
        let c = &ws.editor.read(cx).core;
        (c.sel.map(|s| s.caret.block), c.doc.blocks.clone())
    });
    assert_eq!(sel, Some(blocks[3].id), "on the block after the two pictures");
}

#[gpui::test]
fn a_note_left_meanwhile_gets_them_and_logs_the_change(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-switched");
    crate::persistence::with_conn(|c| learning_skills_store::log::enable_sync(c, None).unwrap());
    let (ws, cx) = open(cx);
    let (note, other) = other_note(&ws, cx);
    caret_in_first(&ws, cx, "SYNC TEST ");
    // The body changes the log holds for the other devices.
    let logged = || {
        let mut out = Vec::new();
        crate::persistence::with_conn(|c| {
            for (ch, _, _) in learning_skills_store::log::pending(c).unwrap() {
                if let learning_skills_store::change::Op::NoteBodySet { body, .. } = ch.op {
                    out.push(body);
                }
            }
        });
        out
    };
    // As if pushed: an unsent change would take the next body in.
    crate::persistence::with_conn(|c| {
        c.execute("UPDATE pending_changes SET sent = 1", []).unwrap();
    });
    paste(&ws, cx, files(&dir, 0, 2));
    // He switches to another note before they're stored.
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    assert!(!logged().iter().any(|b| b.contains("sync-test-0.png")));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(other), "he stays where he went");
    assert_eq!(pictures_in(&ws, cx, other), Vec::<String>::new());
    assert_eq!(pictures_in(&ws, cx, note), names(0, 2), "into the note they were pasted in");
    let on_disk = crate::persistence::load().expect("the temporary library");
    assert_eq!(on_disk.get(note).unwrap().blocks.iter().filter(|b| matches!(b.kind, BlockKind::Image { .. })).count(), 2, "saved");
    assert!(logged().iter().any(|b| b.contains("sync-test-0.png") && b.contains("sync-test-1.png")), "logged, so it syncs");
}

#[gpui::test]
fn a_closed_pane_still_gets_its_note_its_pictures(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-closed");
    let (ws, cx) = open(cx);
    let (_, other) = other_note(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(other, window, cx));
    cx.run_until_parked();
    caret_in_first(&ws, cx, "SYNC TEST ");
    paste(&ws, cx, files(&dir, 0, 2));
    ws.update_in(cx, |ws, window, cx| assert!(ws.close_pane(1, window, cx)));
    cx.run_until_parked();
    assert_eq!(pictures_in(&ws, cx, other), names(0, 2));
}

#[gpui::test]
fn a_note_deleted_meanwhile_gets_nothing_and_says_so(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-deleted");
    let (ws, cx) = open(cx);
    let (note, _) = other_note(&ws, cx);
    caret_in_first(&ws, cx, "SYNC TEST ");
    paste(&ws, cx, files(&dir, 0, 3));
    // Deleted (here, from another window or by a sync) before they're stored.
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.remove(note)));
    cx.run_until_parked();
    let (gone, notice) = ws.read_with(cx, |ws, cx| (!ws.lib(cx).contains(note), ws.editor.read(cx).notice.clone()));
    assert!(gone, "not brought back");
    assert_eq!(notice.as_deref(), Some("The note was deleted, so the 3 pictures weren't added."));
}

#[gpui::test]
fn two_pastes_never_interleave(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-two");
    let (ws, cx) = open(cx);
    let (note, _) = other_note(&ws, cx);
    caret_in_first(&ws, cx, "SYNC TEST ");
    paste(&ws, cx, files(&dir, 0, 3));
    paste(&ws, cx, files(&dir, 3, 3));
    cx.run_until_parked();
    assert_eq!(pictures_in(&ws, cx, note), names(0, 6), "the second after the first");
}

#[gpui::test]
fn a_pane_he_left_gets_them_in_its_own_editor(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("paste-pictures-parked");
    let (ws, cx) = open(cx);
    let (_, other) = other_note(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(other, window, cx));
    cx.run_until_parked();
    caret_in_first(&ws, cx, "SYNC TEST ");
    paste(&ws, cx, files(&dir, 0, 2));
    // He goes to the left pane before they're stored.
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(0, window, cx));
    cx.run_until_parked();
    let in_editor = ws.read_with(cx, |ws, cx| {
        let p = &ws.panes.parked[&1];
        assert_eq!(p.current, Some(other));
        p.editor.read(cx).core.doc.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Image { .. })).count()
    });
    assert_eq!(in_editor, 2, "in the pane's own editor, so its next save keeps them");
    assert_eq!(pictures_in(&ws, cx, other), names(0, 2), "and saved");
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.focused), 0, "he stays in the pane he went to");
}

/// Pictures that couldn't be added: their names and what to do; the raw
/// errors only in Copy Details (brand round 3).
#[test]
fn pictures_that_couldnt_be_added_are_named_plainly() {
    let one = vec![("cat.png".to_string(), "No such file or directory (os error 2)".to_string())];
    let (shown, details) = super::failed_notice(&one);
    assert_eq!(shown, "Couldn't add cat.png. Try adding it again.");
    assert!(details.contains("os error 2"), "{details}");
    let two = vec![("a.png".to_string(), "x".to_string()), ("b.heic".to_string(), "y".to_string())];
    let (shown, _) = super::failed_notice(&two);
    assert_eq!(shown, "Couldn't add 2 pictures: a.png, b.heic. Try adding them again.");
    assert!(!shown.contains("os error"));
}

/// "/Image" typed and picked in the note shown: its file picker is open.
fn slash_image(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.update(|window, _| window.activate_window());
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    cx.simulate_input("/image");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths(), "the open panel opens");
}

fn pick(cx: &mut VisualTestContext, paths: Option<Vec<PathBuf>>) {
    cx.simulate_path_prompt_response(move |_| paths);
    cx.run_until_parked();
}

fn go_to(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) {
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
}

/// Another note clicked while the picker is open: the picture is in the
/// note it was asked for in, below that line.
#[gpui::test]
fn a_picked_picture_goes_into_the_note_it_was_asked_for_in(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("pick-picture-left");
    let (ws, cx) = open(cx);
    let (note, other) = other_note(&ws, cx);
    caret_in_first(&ws, cx, "SYNC TEST ");
    // On a line of its own, below the first.
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let b = &ed.core.doc.blocks[0];
            ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: b.text.text.len() }));
            cx.notify();
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("enter");
    slash_image(&ws, cx);
    go_to(&ws, cx, other);
    pick(cx, Some(files(&dir, 0, 2)));
    assert_eq!((pictures_in(&ws, cx, note), pictures_in(&ws, cx, other)), (names(0, 2), vec![]));
    ws.read_with(cx, |ws, cx| {
        assert_eq!(ws.current, Some(other));
        let blocks = &ws.lib(cx).get(note).unwrap().blocks;
        assert!(blocks[0].text.text.contains("SYNC TEST"));
        assert!(matches!(blocks[1].kind, BlockKind::Image { .. }), "where it was asked for: {blocks:?}");
    });
    let stored = crate::persistence::load().unwrap();
    assert!(stored.get(note).unwrap().blocks.iter().any(|b| matches!(b.kind, BlockKind::Image { .. })), "saved");
}

/// Nothing else done meanwhile: in the note shown, as before.
#[gpui::test]
fn a_picked_picture_in_the_note_still_shown(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("pick-picture-stay");
    let (ws, cx) = open(cx);
    cx.simulate_keystrokes("cmd-n");
    cx.run_until_parked();
    let note = ws.read_with(cx, |ws, _| ws.current).unwrap();
    slash_image(&ws, cx);
    let mut paths = files(&dir, 0, 1);
    paths.push(dir.0.join("notes.txt"));
    pick(cx, Some(paths));
    assert_eq!(pictures_in(&ws, cx, note), names(0, 1));
    ws.read_with(cx, |ws, cx| assert!(matches!(ws.editor.read(cx).core.doc.blocks[0].kind, BlockKind::Image { .. }), "in the empty line's place"));
    let after = ws.read_with(cx, |ws, cx| {
        let c = &ws.editor.read(cx).core;
        c.sel.and_then(|s| c.doc.blocks.iter().position(|b| b.id == s.caret.block))
    });
    assert_eq!(after, Some(1), "the caret on the line after it");
}

/// An empty new note waits for its picture; Cancel, and it goes, as an
/// empty note left does.
#[gpui::test]
fn an_empty_note_waits_for_the_picker(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("pick-picture-empty");
    let (ws, cx) = open(cx);
    let first = ws.read_with(cx, |ws, _| ws.current).unwrap();
    for picked in [true, false] {
        cx.simulate_keystrokes("cmd-n");
        cx.run_until_parked();
        let note = ws.read_with(cx, |ws, _| ws.current).unwrap();
        slash_image(&ws, cx);
        go_to(&ws, cx, first);
        assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(note)), "it waits");
        pick(cx, picked.then(|| files(&dir, 0, 1)));
        assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(note)), picked);
        assert_eq!(pictures_in(&ws, cx, note), if picked { names(0, 1) } else { vec![] });
        assert_eq!(pictures_in(&ws, cx, first), Vec::<String>::new());
    }
}

/// The note deleted while the picker is open: the picture goes nowhere,
/// not even into a new note that has its id now, and that's said.
#[gpui::test]
fn a_picked_picture_for_a_deleted_note_goes_nowhere(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("pick-picture-gone");
    let (ws, cx) = open(cx);
    let first = ws.read_with(cx, |ws, _| ws.current).unwrap();
    let make = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        let id = sh.library.create_note("SYNC TEST picture", None).unwrap();
        crate::persistence::save_changes(&mut sh.library);
        id
    }));
    let note = make(&ws, cx);
    go_to(&ws, cx, note);
    slash_image(&ws, cx);
    go_to(&ws, cx, first);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        sh.library.remove(note);
        crate::persistence::save_changes(&mut sh.library);
        // Read again, as after a sync round: the id is free then.
        sh.library = crate::persistence::load().unwrap();
    }));
    cx.run_until_parked();
    let new = make(&ws, cx);
    assert_eq!(new, note, "the id is used again, or this tests less than it says");
    pick(cx, Some(files(&dir, 0, 1)));
    assert_eq!((pictures_in(&ws, cx, new), pictures_in(&ws, cx, first)), (vec![], vec![]));
    let said = ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text());
    assert_eq!(said.as_deref(), Some("The note was deleted, so the picture wasn't added."));
}

/// Its group closed while the picker is open: in the note all the same.
#[gpui::test]
fn a_picked_picture_after_its_group_closed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("pick-picture-group");
    let (ws, cx) = open(cx);
    let (note, other) = other_note(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(other, window, cx));
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| assert_eq!((ws.current, ws.panes.count()), (Some(other), 2)));
    // A caret, on a line of its own.
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let b = &ed.core.doc.blocks[0];
            ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: b.text.text.len() }));
            cx.notify();
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("enter");
    slash_image(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.close_pane(ws.panes.focused, window, cx));
    cx.run_until_parked();
    pick(cx, Some(files(&dir, 0, 1)));
    assert_eq!((pictures_in(&ws, cx, other), pictures_in(&ws, cx, note)), (names(0, 1), vec![]));
}

/// Two pickers for the same line: the second one's go after the first's.
#[gpui::test]
fn two_pickers_for_the_same_line(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("pick-picture-twice");
    let (ws, cx) = open(cx);
    let (note, _) = other_note(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.doc.blocks = learning_skills_core::format::markdown::from_markdown("One\n\nTwo\n\nThree\n\n");
            let b = &ed.core.doc.blocks[0];
            ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: b.text.text.len() }));
            ed.core.touch();
            cx.notify();
        })
    });
    cx.update(|window, _| window.activate_window());
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    slash_image(&ws, cx);
    slash_image(&ws, cx);
    pick(cx, Some(files(&dir, 0, 1)));
    pick(cx, Some(files(&dir, 1, 1)));
    assert_eq!(pictures_in(&ws, cx, note), names(0, 2));
    ws.read_with(cx, |ws, cx| {
        let blocks = &ws.lib(cx).get(note).unwrap().blocks;
        let at = |t: &str| blocks.iter().position(|b| b.text.text == t).unwrap();
        let pictures: Vec<usize> = (0..blocks.len()).filter(|&i| matches!(blocks[i].kind, BlockKind::Image { .. })).collect();
        assert!(pictures.iter().all(|&i| at("One") < i && i < at("Two")), "{blocks:?}");
    });
}
