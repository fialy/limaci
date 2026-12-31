//! A note without a title gets one from its first line (`auto_title`).
//! Made-up notes in test folders; real keys, but no window on screen.

use crate::app::Workspace;
use crate::app::panes::Side;
use crate::persistence::{self, TestDir, load};
use crate::phone::Round;
use gpui::{ClipboardItem, Entity, EntityInputHandler, TestAppContext, VisualTestContext};
use learning_skills_core::editor::{Pos, Sel};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Marks, RichText};

type Ws = Entity<Workspace>;

fn open(cx: &mut TestAppContext) -> (Ws, &mut VisualTestContext) {
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (ws, cx)
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

fn typed(cx: &mut VisualTestContext, t: &str) {
    cx.simulate_input(t);
    cx.run_until_parked();
}

fn paste(cx: &mut VisualTestContext, t: &str) {
    cx.write_to_clipboard(ClipboardItem::new_string(t.into()));
    keys(cx, "cmd-v");
}

/// The title in the app and the editor, which must be the stored one.
#[track_caller]
fn title(ws: &Ws, id: DocId, cx: &mut VisualTestContext) -> String {
    let (now, shown) = ws.read_with(cx, |ws, cx| {
        let shown = (ws.current == Some(id)).then(|| ws.editor.read(cx).core.doc.title.text.clone());
        (ws.lib(cx).get(id).expect("the note").title.text.clone(), shown)
    });
    assert_eq!(load().unwrap().get(id).expect("stored").title.text, now, "stored");
    if let Some(shown) = shown {
        assert_eq!(shown, now, "in the editor");
    }
    now
}

fn text(ws: &Ws, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().map(|b| b.text.text.clone()).collect())
}

fn show(ws: &Ws, id: DocId, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
}

/// The caret in paragraph `i`, at `offset`, as after a click there.
fn caret(ws: &Ws, i: usize, offset: usize, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let block = ed.core.doc.blocks[i].id;
            ed.core.sel = Some(Sel::caret(Pos { block, offset }));
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// A stored note, as from before this session.
fn older(ws: &Ws, title: &str, md: &str, cx: &mut VisualTestContext) -> DocId {
    let id = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let id = s.library.create_note(title, None).unwrap();
            s.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(md);
            s.library.mark_dirty(id);
            persistence::save_changes(&mut s.library);
            id
        })
    });
    cx.run_until_parked();
    id
}

/// A new tab, on to its text.
fn new_text(ws: &Ws, cx: &mut VisualTestContext) {
    keys(cx, "cmd-t");
    keys(cx, "enter");
    assert!(ws.read_with(cx, |ws, _| ws.current.is_none()));
}

fn current(ws: &Ws, cx: &mut VisualTestContext) -> DocId {
    ws.read_with(cx, |ws, _| ws.current).expect("a note")
}

#[gpui::test]
fn a_new_note_is_named_by_its_first_line_until_return(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-new");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    typed(cx, "R");
    let id = current(&ws, cx);
    assert_eq!(title(&ws, id, cx), "R");
    typed(cx, "ust  is fun");
    assert_eq!(title(&ws, id, cx), "Rust is fun");
    keys(cx, "enter");
    typed(cx, "second");
    assert_eq!(title(&ws, id, cx), "Rust is fun");
    assert_eq!(text(&ws, cx), ["Rust  is fun", "second"], "the words stay");
    // Settled: the line edited later changes nothing.
    caret(&ws, 0, 0, cx);
    typed(cx, "Why ");
    assert_eq!(title(&ws, id, cx), "Rust is fun");
    // Nor do the words below, once the line is gone.
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let block = ed.core.doc.blocks[0].id;
            let end = ed.core.doc.blocks[0].text.text.len();
            ed.core.sel = Some(Sel { anchor: Pos { block, offset: 0 }, caret: Pos { block, offset: end } });
            cx.notify();
        })
    });
    keys(cx, "backspace");
    assert_eq!(text(&ws, cx), ["", "second"]);
    assert_eq!(title(&ws, id, cx), "Rust is fun");
}

#[gpui::test]
fn cmd_ns_note_gets_one_after_return_in_its_empty_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-cmd-n");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-n");
    let id = current(&ws, cx);
    keys(cx, "enter");
    typed(cx, "Plan");
    assert_eq!(title(&ws, id, cx), "Plan");
}

#[gpui::test]
fn an_older_note_with_notes_under_it_gets_one_only_when_typed_in(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-older");
    let (ws, cx) = open(cx);
    let first = current(&ws, cx);
    for (i, blank) in ["", "   "].into_iter().enumerate() {
        let id = older(&ws, blank, "The Rust book\n\nsecond", cx);
        let child = ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.create_note("Ownership", Some(id)).unwrap()));
        let changed = load().unwrap().get(id).unwrap().modified_at;
        show(&ws, id, cx);
        keys(cx, "right down up");
        assert_eq!(title(&ws, id, cx), blank);
        assert_eq!(load().unwrap().get(id).unwrap().modified_at, changed, "only opened");
        show(&ws, first, cx);
        assert_eq!(title(&ws, id, cx), blank, "opened and left");
        show(&ws, id, cx);
        if i == 0 {
            caret(&ws, 1, 6, cx);
            typed(cx, "!");
        } else {
            caret(&ws, 0, 13, cx);
            typed(cx, "s");
        }
        assert_eq!(title(&ws, id, cx), ["The Rust book", "The Rust books"][i]);
        assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).children(id).to_vec()), [child]);
        assert!(load().unwrap().contains(id));
    }
}

#[gpui::test]
fn a_click_an_arrow_or_another_note_settles_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-settles");
    let (ws, cx) = open(cx);
    let first = current(&ws, cx);
    for how in ["click", "arrow", "note", "tab", "window"] {
        let id = older(&ws, "", "\n\nsecond", cx);
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |s, _| {
                let line = Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Text);
                s.library.get_mut(id).unwrap().blocks.insert(0, line);
                s.library.mark_dirty(id);
                persistence::save_changes(&mut s.library);
            })
        });
        show(&ws, id, cx);
        caret(&ws, 0, 0, cx);
        typed(cx, "One");
        assert_eq!(title(&ws, id, cx), "One", "{how}");
        match how {
            "click" => caret(&ws, 1, 2, cx),
            "arrow" => keys(cx, "down"),
            "note" => show(&ws, first, cx),
            "tab" => keys(cx, "cmd-t"),
            _ => {
                cx.deactivate_window();
                cx.update(|window, _| window.activate_window());
                cx.run_until_parked();
            }
        }
        show(&ws, id, cx);
        caret(&ws, 0, 3, cx);
        typed(cx, " more");
        assert_eq!(title(&ws, id, cx), "One", "{how}");
    }
}

#[gpui::test]
fn a_given_title_is_never_replaced(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-given");
    let (ws, cx) = open(cx);
    let named = older(&ws, "Mine", "", cx);
    show(&ws, named, cx);
    ws.update_in(cx, |ws, window, cx| ws.editor.update(cx, |ed, cx| ed.start_writing(window, cx)));
    typed(cx, "words");
    assert_eq!(title(&ws, named, cx), "Mine");
    // Named while the title follows; then all of it deleted.
    new_text(&ws, cx);
    typed(cx, "one");
    let id = current(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(id, None, window, cx));
    cx.run_until_parked();
    keys(cx, "cmd-a");
    typed(cx, "Named");
    keys(cx, "enter");
    typed(cx, " two");
    assert_eq!(title(&ws, id, cx), "Named");
    keys(cx, "cmd-a backspace");
    assert_eq!(title(&ws, id, cx), "Named", "not ours to empty");
}

#[gpui::test]
fn nothing_is_written_while_the_title_is_typed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-renaming");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "text", cx);
    show(&ws, id, cx);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(id, None, window, cx));
    cx.run_until_parked();
    // Words that come into the text meanwhile (a dictation, say).
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.insert("more ");
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(title(&ws, id, cx), "");
    typed(cx, "By hand");
    keys(cx, "enter");
    assert_eq!(title(&ws, id, cx), "By hand");
}

#[gpui::test]
fn all_deleted_or_undone_empties_it_and_the_note_goes(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-emptied");
    let (ws, cx) = open(cx);
    let first = current(&ws, cx);
    let n = load().unwrap().len();
    for undo in [false, true] {
        new_text(&ws, cx);
        typed(cx, "abc");
        let id = current(&ws, cx);
        assert_eq!(title(&ws, id, cx), "abc");
        if undo {
            keys(cx, "cmd-z");
            assert_eq!(title(&ws, id, cx), "");
            // Redone: named again.
            keys(cx, "cmd-shift-z");
            assert_eq!((title(&ws, id, cx), text(&ws, cx)), ("abc".into(), vec!["abc".to_string()]));
            keys(cx, "cmd-z");
        } else {
            keys(cx, "backspace backspace backspace");
        }
        assert_eq!(title(&ws, id, cx), "");
        assert!(cx.debug_bounds("new-tab-list").is_some(), "the new tab's list again");
        show(&ws, first, cx);
        assert!(!ws.read_with(cx, |ws, cx| ws.lib(cx).contains(id)), "left blank: gone");
        assert_eq!(load().unwrap().len(), n);
    }
}

#[gpui::test]
fn undo_keeps_its_steps_and_the_caret_its_place(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-undo");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "first\n\nsecond", cx);
    show(&ws, id, cx);
    caret(&ws, 0, 2, cx);
    typed(cx, "X");
    assert_eq!(title(&ws, id, cx), "fiXrst");
    ws.read_with(cx, |ws, cx| {
        let core = &ws.editor.read(cx).core;
        assert_eq!(core.sel.map(|s| (s.caret.block, s.caret.offset)), Some((core.doc.blocks[0].id, 3)));
    });
    keys(cx, "cmd-z");
    assert_eq!(text(&ws, cx), ["first", "second"]);
    assert!(!ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.can_undo()), "one key, one step");
    keys(cx, "cmd-shift-z");
    assert_eq!(text(&ws, cx), ["fiXrst", "second"]);
}

#[gpui::test]
fn a_composition_and_the_menus_are_waited_for(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-waits");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    typed(cx, "Caf");
    let id = current(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.editor.update(cx, |ed, cx| ed.replace_and_mark_text_in_range(None, "´", None, window, cx)));
    cx.run_until_parked();
    assert_eq!(title(&ws, id, cx), "Caf");
    assert!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).marked.is_some()), "still composing");
    ws.update_in(cx, |ws, window, cx| ws.editor.update(cx, |ed, cx| ed.replace_text_in_range(None, "é", window, cx)));
    cx.run_until_parked();
    assert_eq!(title(&ws, id, cx), "Café");
    // The slash menu, picked: a heading, without its words.
    typed(cx, " /hea");
    assert_eq!(title(&ws, id, cx), "Café");
    keys(cx, "enter");
    typed(cx, "x");
    assert!(!title(&ws, id, cx).contains('/'));
    // `[[` typed, then the note left: only his words.
    new_text(&ws, cx);
    typed(cx, "See [[Ru");
    let id = current(&ws, cx);
    assert_eq!(title(&ws, id, cx), "See");
    let first = ws.read_with(cx, |ws, cx| ws.lib(cx).roots()[0]);
    show(&ws, first, cx);
    assert_eq!(title(&ws, id, cx), "See");
}

#[gpui::test]
fn markdown_typed_as_a_shorthand_isnt_in_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-shorthand");
    let (ws, cx) = open(cx);
    for (typing, want) in [("# Plan", "Plan"), ("- Milk", "Milk"), ("**Bold** move", "Bold move"), ("[ ] Call", "Call")] {
        new_text(&ws, cx);
        for c in typing.chars() {
            typed(cx, &c.to_string());
            let id = current(&ws, cx);
            let t = title(&ws, id, cx);
            assert!(!t.contains(['#', '-', '[', ']']) && t != "*", "{typing}: {t:?}");
        }
        let id = current(&ws, cx);
        assert_eq!(title(&ws, id, cx), want);
    }
}

#[gpui::test]
fn a_paste_of_several_lines_gives_the_first(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-paste");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    paste(cx, "# 学习 Rust 🦀\n\nSecond line\n\nThird");
    let id = current(&ws, cx);
    assert_eq!(title(&ws, id, cx), "学习 Rust 🦀");
    typed(cx, " and on");
    assert_eq!(title(&ws, id, cx), "学习 Rust 🦀");
}

/// A link that shows "Untitled" in another note.
fn link_to(ws: &Ws, to: DocId, cx: &mut VisualTestContext) -> DocId {
    let from = older(ws, "Links", "", cx);
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let url = learning_skills_core::links::NoteLink::note(sh.library.slug(to).unwrap()).url();
            let mut link = Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Text);
            link.text = RichText::default();
            link.text.push(&learning_skills_core::links::shown_title(""), Marks { link: Some(url), ..Marks::default() });
            sh.library.get_mut(from).unwrap().blocks = vec![link];
            sh.library.mark_dirty(from);
            persistence::save_changes(&mut sh.library);
        });
    });
    from
}

#[gpui::test]
fn links_show_it_once_it_stays(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-links");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "Rust", cx);
    let from = link_to(&ws, id, cx);
    let shown = || load().unwrap().get(from).unwrap().blocks[0].text.text.clone();
    let before = shown();
    show(&ws, id, cx);
    caret(&ws, 0, 4, cx);
    typed(cx, " book");
    assert_eq!(shown(), before, "not on every key");
    keys(cx, "enter");
    assert_eq!(shown(), "Rust book");
}

/// Its links' new words are no typing: an untitled note open with a link
/// to a note that's renamed stays untitled.
#[gpui::test]
fn a_links_new_words_give_no_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-link-words");
    let (ws, cx) = open(cx);
    let to = older(&ws, "", "x", cx);
    let from = link_to(&ws, to, cx);
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            s.library.set_title(from, "");
            persistence::save_changes(&mut s.library);
        })
    });
    show(&ws, from, cx);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(to, Some(crate::sidebar::Slot::Tree), window, cx));
    cx.run_until_parked();
    typed(cx, "Target");
    keys(cx, "enter");
    assert_eq!(text(&ws, cx), ["Target"]);
    assert_eq!(title(&ws, from, cx), "");
}

#[gpui::test]
fn quitting_or_closing_right_after_typing_keeps_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-quit");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "Rust", cx);
    let from = link_to(&ws, id, cx);
    show(&ws, id, cx);
    caret(&ws, 0, 4, cx);
    // The key, and the app's end before its editor is heard.
    ws.update_in(cx, |ws, window, cx| {
        ws.editor.update(cx, |ed, _| ed.core.insert(" book"));
        ws.name_before_leaving(crate::app::Goes::App, window, cx);
        ws.leave_for_good(cx);
    });
    let lib = load().unwrap();
    assert_eq!(lib.get(id).unwrap().title.text, "Rust book");
    assert_eq!(lib.get(from).unwrap().blocks[0].text.text, "Rust book");
}

#[gpui::test]
fn the_apps_end_keeps_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-app-end");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    cx.simulate_input("Quick");
    let id = current(&ws, cx);
    cx.cx.app.borrow_mut().shutdown();
    drop(ws);
    let lib = load().unwrap();
    let doc = lib.get(id).expect("kept");
    assert_eq!((doc.title.text.as_str(), doc.blocks[0].text.text.as_str()), ("Quick", "Quick"));
}

#[gpui::test]
fn two_panes_on_one_note_agree(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-panes");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "one\n\ntwo", cx);
    show(&ws, id, cx);
    ws.update_in(cx, |ws, window, cx| ws.split_with(id, Side::Right, window, cx));
    cx.run_until_parked();
    caret(&ws, 0, 3, cx);
    typed(cx, "!");
    let in_panes = |ws: &Ws, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.panes.parked.values().map(|p| p.editor.read(cx).core.doc.title.text.clone()).collect::<Vec<_>>());
    assert_eq!(title(&ws, id, cx), "one!");
    assert_eq!(in_panes(&ws, cx), ["one!"]);
    // The other pane, its caret in that line too: settled.
    let other = ws.read_with(cx, |ws, _| *ws.panes.parked.keys().next().unwrap());
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(other, window, cx));
    cx.run_until_parked();
    caret(&ws, 0, 4, cx);
    typed(cx, "?");
    assert_eq!(title(&ws, id, cx), "one!");
    assert_eq!(in_panes(&ws, cx), ["one!"]);
}

#[gpui::test]
fn two_windows_on_one_note_agree(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-windows");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let id = older(&a, "", "one\n\ntwo", acx);
    show(&a, id, acx);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(id), window, cx));
    bcx.run_until_parked();
    acx.update(|window, _| window.activate_window());
    acx.run_until_parked();
    caret(&a, 0, 3, acx);
    typed(acx, "!");
    assert_eq!(title(&a, id, acx), "one!");
    assert_eq!(title(&b, id, bcx), "one!");
    bcx.update(|window, _| window.activate_window());
    bcx.run_until_parked();
    caret(&b, 0, 4, bcx);
    typed(bcx, "?");
    assert_eq!(title(&b, id, bcx), "one!", "settled when the window was left");
    assert_eq!(title(&a, id, acx), "one!");
}

#[gpui::test]
fn what_sync_or_the_ai_puts_there_gives_none(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-sync-text");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "one", cx);
    show(&ws, id, cx);
    crate::unsaved_sync_tests::change_on_disk(id, "from the iPhone");
    let round = Round { changed: true, from: vec![(id, "SYNC TEST iPhone".into())], ..Round::default() };
    ws.update(cx, |ws, cx| ws.after_phone_sync(round, cx));
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), ["from the iPhone"]);
    assert_eq!(title(&ws, id, cx), "");
    // The AI's edit of the open note.
    ws.update(cx, |ws, cx| {
        let shown = ws.save_before_ai(cx);
        let mut doc = ws.lib(cx).get(id).cloned().unwrap();
        doc.blocks[0].text = RichText::plain("from the AI");
        ws.shared.update(cx, |s, _| {
            s.library.set_doc(id, doc);
            persistence::save_changes(&mut s.library);
        });
        ws.show_ai_edits(shown, cx);
    });
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), ["from the AI"]);
    assert_eq!(title(&ws, id, cx), "");
    // ⌘Z of it gives back what was there, and no title.
    keys(cx, "cmd-z");
    assert_eq!(text(&ws, cx), ["from the iPhone"]);
    assert_eq!(title(&ws, id, cx), "");
}

fn title_on_disk(id: DocId, title: &str) {
    let mut disk = load().unwrap();
    disk.set_title(id, title);
    learning_skills_store::save_changes_in(&persistence::open().unwrap(), &mut disk, 1).unwrap();
}

#[gpui::test]
fn a_title_from_sync_wins_while_it_follows(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-sync-title");
    let (ws, cx) = open(cx);
    // Shown by the round, then typed on; or typed on before the round
    // is over here.
    for heard in [true, false] {
        new_text(&ws, cx);
        typed(cx, "abc");
        let id = current(&ws, cx);
        assert_eq!(title(&ws, id, cx), "abc");
        title_on_disk(id, "Given");
        let round = || Round { changed: true, from: vec![(id, "SYNC TEST iPhone".into())], ..Round::default() };
        if heard {
            ws.update(cx, |ws, cx| ws.after_phone_sync(round(), cx));
            cx.run_until_parked();
        }
        typed(cx, "d");
        assert_eq!(title(&ws, id, cx), "Given", "{heard}");
        ws.update(cx, |ws, cx| ws.after_phone_sync(round(), cx));
        cx.run_until_parked();
        typed(cx, "e");
        assert_eq!(title(&ws, id, cx), "Given", "{heard}");
        assert_eq!(text(&ws, cx), ["abcde"]);
    }
}


/// Keys that leave the automatic title as it is, or are in a line it
/// doesn't come from, save the note too: never over a title a round
/// stored that this window hasn't heard of.
#[gpui::test]
fn a_stored_title_isnt_written_over_by_any_key(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-stored");
    let (ws, cx) = open(cx);
    let long = "one two three four five six seven eight nine ten eleven twelve";
    for (first, how) in [("abc", "space"), (long, "past the end"), ("abc", "second line"), ("```", "code")] {
        let id = older(&ws, "", "\n\nx", cx);
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |s, _| {
                let line = Block::new(BlockId(learning_skills_core::block::random_block_id()), if how == "code" { BlockKind::Code { lang: None } } else { BlockKind::Text });
                s.library.get_mut(id).unwrap().blocks.insert(0, line);
                s.library.mark_dirty(id);
                persistence::save_changes(&mut s.library);
            })
        });
        show(&ws, id, cx);
        caret(&ws, 0, 0, cx);
        if how != "code" {
            typed(cx, first);
            assert!(!title(&ws, id, cx).is_empty(), "{how}");
        }
        title_on_disk(id, "Given");
        match how {
            "space" => typed(cx, " "),
            "second line" => {
                caret(&ws, 1, 0, cx);
                typed(cx, "y");
            }
            _ => typed(cx, "z"),
        }
        assert_eq!(title(&ws, id, cx), "Given", "{how}");
        typed(cx, "z");
        assert_eq!(title(&ws, id, cx), "Given", "{how}");
    }
}

/// A save that failed leaves the note waiting: its next save doesn't
/// write over a title stored meanwhile, in front or not.
#[gpui::test]
fn a_save_tried_again_keeps_a_stored_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-retry");
    let (ws, cx) = open(cx);
    let first = current(&ws, cx);
    for left in [false, true] {
        let id = older(&ws, "", "abc", cx);
        show(&ws, id, cx);
        caret(&ws, 0, 3, cx);
        typed(cx, "d");
        if left {
            show(&ws, first, cx);
        }
        // As after a failed save: the library's words aren't stored.
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |s, _| s.library.mark_dirty(id));
            title_on_disk(id, "Given");
            ws.persist_structure(cx);
        });
        cx.run_until_parked();
        assert_eq!(title(&ws, id, cx), "Given", "left: {left}");
    }
}

/// ⌘Z and then ⇧⌘Z of what the AI wrote is no typing; nor Vim's u and ⌃r.
#[gpui::test]
fn redoing_the_ais_words_gives_none(cx: &mut TestAppContext) {
    redo_of_the_ai(cx, false);
}

#[gpui::test]
fn redoing_the_ais_words_with_vim_gives_none(cx: &mut TestAppContext) {
    redo_of_the_ai(cx, true);
}

fn redo_of_the_ai(cx: &mut TestAppContext, vim: bool) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new(if vim { "auto-title-redo-vim" } else { "auto-title-redo-ai" });
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "one", cx);
    show(&ws, id, cx);
    if vim {
        ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.set_vim(true, true, cx)));
        ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
        cx.run_until_parked();
        caret(&ws, 0, 0, cx);
    }
    ws.update(cx, |ws, cx| {
        let shown = ws.save_before_ai(cx);
        let mut doc = ws.lib(cx).get(id).cloned().unwrap();
        doc.blocks[0].text = RichText::plain("from the AI");
        ws.shared.update(cx, |s, _| {
            s.library.set_doc(id, doc);
            persistence::save_changes(&mut s.library);
        });
        ws.show_ai_edits(shown, cx);
    });
    cx.run_until_parked();
    keys(cx, if vim { "u" } else { "cmd-z" });
    assert_eq!(title(&ws, id, cx), "");
    assert_eq!(text(&ws, cx), ["one"]);
    keys(cx, if vim { "ctrl-r" } else { "cmd-shift-z" });
    assert_eq!(text(&ws, cx), ["from the AI"]);
    assert_eq!(title(&ws, id, cx), "");
}

/// Its name stays while the note still has words, in code too.
#[gpui::test]
fn it_stays_while_there_are_words(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-code-left");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "Confi\n\n```\nlet x = 1;\n```", cx);
    show(&ws, id, cx);
    caret(&ws, 0, 5, cx);
    typed(cx, "g");
    assert_eq!(title(&ws, id, cx), "Config");
    caret(&ws, 1, 0, cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let block = ed.core.doc.blocks[0].id;
            ed.core.sel = Some(Sel { anchor: Pos { block, offset: 0 }, caret: Pos { block, offset: 6 } });
            ed.core.insert("");
            ed.core.touch();
            cx.notify();
        })
    });
    keys(cx, "backspace");
    assert_eq!(title(&ws, id, cx), "Config");
}

/// A note with a link, open in the other pane and another window: they
/// show the new title too, and what's typed there next keeps it.
#[gpui::test]
fn a_link_in_another_pane_or_window_keeps_the_new_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-link-panes");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "Rus", cx);
    let from = link_to(&ws, id, cx);
    show(&ws, from, cx);
    let left = ws.read_with(cx, |ws, _| ws.panes.focused);
    ws.update_in(cx, |ws, window, cx| ws.split_with(id, Side::Right, window, cx));
    cx.run_until_parked();
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(from), window, cx));
    bcx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(id));
    caret(&ws, 0, 3, cx);
    typed(cx, "t");
    // The other pane: that settles it.
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(left, window, cx));
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), ["Rust"]);
    assert_eq!(text(&b, bcx), ["Rust"]);
    let stored = || load().unwrap().get(from).unwrap().blocks[0].text.text.clone();
    caret(&ws, 0, 4, cx);
    typed(cx, "!");
    assert!(stored().starts_with("Rust"), "{}", stored());
    bcx.update(|window, _| window.activate_window());
    bcx.run_until_parked();
    let end = text(&b, bcx)[0].len();
    caret(&b, 0, end, bcx);
    typed(bcx, "?");
    assert!(stored().starts_with("Rust"), "{}", stored());
}

/// The links wait for the end of a round under way.
#[gpui::test]
fn links_wait_for_a_rounds_end(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-links-round");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "Rus", cx);
    let from = link_to(&ws, id, cx);
    show(&ws, id, cx);
    caret(&ws, 0, 3, cx);
    typed(cx, "t");
    let round = |on: bool, cx: &mut VisualTestContext| ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.account_sync.syncing = on));
    round(true, cx);
    keys(cx, "enter");
    typed(cx, "x");
    let stored = || load().unwrap().get(from).unwrap().blocks[0].text.text.clone();
    assert_ne!(stored(), "Rust");
    round(false, cx);
    ws.update(cx, |ws, cx| ws.end_round(None, cx));
    cx.run_until_parked();
    assert_eq!(stored(), "Rust");
}

fn later() {
    // A later time by the clock.
    std::thread::sleep(std::time::Duration::from_millis(5));
}

/// The app quit and opened again: what it remembered of its titles is gone.
fn reopened(ws: &Ws, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.auto_titles = Default::default()));
}

/// A title typed on the phone after the automatic one wins on both, also
/// when the Mac's app was closed and opened before the round.
#[gpui::test]
fn a_later_given_title_wins_on_both_devices(cx: &mut TestAppContext) {
    use crate::phone_harness_tests::{mac_round, note_from_phone, open, pair_phone, stop_hub};
    let _look = crate::design::theme_tests::hold_look();
    let dir = TestDir::new("auto-title-two-given");
    let (ws, cx) = open(cx);
    let phone = pair_phone(&ws, &dir, cx);
    for reopen in [false, true] {
        let (id, uid) = note_from_phone(&phone, "", "abc", &ws, cx);
        show(&ws, id, cx);
        caret(&ws, 0, 3, cx);
        typed(cx, "d");
        assert_eq!(title(&ws, id, cx), "abcd");
        later();
        phone.engine.rename(uid.clone(), "Given".into()).unwrap();
        if reopen {
            reopened(&ws, cx);
        }
        phone.sync();
        mac_round(&ws, cx);
        phone.sync();
        assert_eq!(title(&ws, id, cx), "Given");
        assert_eq!(phone.engine.note(uid).unwrap().title, "Given");
        typed(cx, "e");
        assert_eq!(title(&ws, id, cx), "Given");
    }
    stop_hub(&ws, cx);
}

/// A title given on the phone before the words were typed here wins too: an
/// automatic one has a clock just after the title it replaces. Said on the
/// phone; here only when both met in this Mac's own round.
fn an_earlier_given_title_wins(cx: &mut TestAppContext, mac_first: bool) {
    use crate::phone_harness_tests::{mac_round, note_from_phone, open, pair_phone, stop_hub};
    let _look = crate::design::theme_tests::hold_look();
    let dir = TestDir::new(if mac_first { "auto-title-lost-mac" } else { "auto-title-lost-phone" });
    let (ws, cx) = open(cx);
    let phone = pair_phone(&ws, &dir, cx);
    let round = || phone.engine.sync_once("127.0.0.1".into(), phone.port, phone.token.clone(), true, 400).unwrap();
    let (id, uid) = note_from_phone(&phone, "", "abc", &ws, cx);
    show(&ws, id, cx);
    phone.engine.rename(uid.clone(), "Given".into()).unwrap();
    later();
    caret(&ws, 0, 3, cx);
    typed(cx, "d");
    assert_eq!(title(&ws, id, cx), "abcd");
    if mac_first {
        mac_round(&ws, cx);
    }
    let mut said = round().titles_dropped;
    mac_round(&ws, cx);
    said.extend(round().titles_dropped);
    assert_eq!(title(&ws, id, cx), "Given");
    assert_eq!(phone.engine.note(uid).unwrap().title, "Given", "the same on both");
    let notice = ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text());
    assert_eq!(notice.as_ref().is_some_and(|n| n.contains("abcd") && n.contains("Given")), !mac_first, "{notice:?}");
    let said: Vec<_> = said.iter().map(|d| (d.kept.as_str(), d.dropped.as_str())).collect();
    assert_eq!(said, [("Given", "abcd")]);
    typed(cx, "e");
    assert_eq!(title(&ws, id, cx), "Given");
    stop_hub(&ws, cx);
}

#[gpui::test]
fn an_earlier_given_title_wins_when_it_was_at_the_hub_first(cx: &mut TestAppContext) {
    an_earlier_given_title_wins(cx, false);
}

#[gpui::test]
fn an_earlier_given_title_wins_when_the_automatic_one_was_there_first(cx: &mut TestAppContext) {
    an_earlier_given_title_wins(cx, true);
}

/// A title given on the phone and one made here, in either order: both
/// come to rest on the given one.
#[gpui::test]
fn a_given_and_an_automatic_title_come_to_rest(cx: &mut TestAppContext) {
    use crate::phone_harness_tests::{mac_round, note_from_phone, open, pair_phone, stop_hub};
    let _look = crate::design::theme_tests::hold_look();
    let dir = TestDir::new("auto-title-two-macs");
    let (ws, cx) = open(cx);
    let phone = pair_phone(&ws, &dir, cx);
    for here_last in [true, false] {
        let (id, uid) = note_from_phone(&phone, "", "abc", &ws, cx);
        show(&ws, id, cx);
        if here_last {
            phone.engine.rename(uid.clone(), "theirs".into()).unwrap();
            later();
        }
        caret(&ws, 0, 3, cx);
        typed(cx, "d");
        if !here_last {
            later();
            phone.engine.rename(uid.clone(), "theirs".into()).unwrap();
        }
        phone.sync();
        let want = "theirs";
        for _ in 0..2 {
            mac_round(&ws, cx);
            phone.sync();
            assert_eq!(title(&ws, id, cx), want);
            assert_eq!(phone.engine.note(uid.clone()).unwrap().title, want);
        }
    }
    stop_hub(&ws, cx);
}

/// Every note as the AI can read it: the lists, each note, a search for
/// `words`, the window, and the line sent with each message.
fn all_the_ai_sees(ws: &Ws, words: &str, cx: &mut VisualTestContext) -> String {
    use serde_json::json;
    ws.read_with(cx, |ws, cx| {
        let access = crate::ai_lock::access().unwrap();
        let mut lib = load().unwrap();
        let dir = persistence::assets_dir();
        let ctx = crate::mcp::Ctx { assets: &dir, web_ok: false };
        let mut calls = vec![("list_notes", json!({}))];
        for w in words.split(' ').chain([words]) {
            calls.push(("search", json!({ "query": w })));
        }
        for id in lib.card_states().into_iter().map(|(id, _)| id).filter(|&id| access.visible(id)) {
            calls.push(("read_note", json!({ "id_or_slug": format!("id:{}", id.0) })));
            calls.push(("read_note", json!({ "id_or_slug": format!("id:{}", id.0), "blocks": true })));
        }
        let mut out = String::new();
        for (tool, args) in calls {
            let r = crate::mcp::apply(&mut lib, &ctx, &access, tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"));
            r.iter().filter_map(|p| p["text"].as_str()).for_each(|t| {
                // A search's answer may repeat what was asked for.
                out.push_str(&if tool == "search" { t.replace(&format!("\"{}\"", args["query"].as_str().unwrap()), "") } else { t.to_string() });
                out.push('\n');
            });
        }
        out.push_str(&ws.with_ai_view(cx, |lib, view| crate::ai_context::context(lib, &access, view).to_string()));
        out.push_str(&ws.on_screen(cx).unwrap());
        // The open note as a chat's message carries it.
        out.push_str(&format!("{:?}", crate::ai_lock::open_note(&lib, ws.current, &access)));
        out
    })
}

/// A locked note named by its own words, also in the links to it, and one
/// locked under a locked note: none of those words reach the AI, whether
/// it's the note in front, in a tab behind, or gone from the window.
#[gpui::test]
fn a_locked_notes_new_title_never_reaches_the_ai(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-locked");
    let (ws, cx) = open(cx);
    let first = current(&ws, cx);
    let id = older(&ws, "", "zebrafis", cx);
    let from = link_to(&ws, id, cx);
    persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], true).unwrap());
    ws.update_in(cx, |ws, window, cx| ws.open_in_new_tab(id, false, window, cx));
    cx.run_until_parked();
    caret(&ws, 0, 8, cx);
    typed(cx, "h quokka");
    assert_eq!(title(&ws, id, cx), "zebrafish quokka");
    let check = |ws: &Ws, when: &str, cx: &mut VisualTestContext| {
        let seen = all_the_ai_sees(ws, "zebrafish quokka", cx).to_lowercase();
        assert!(seen.contains("links"), "the note that links to it is there");
        assert!(!seen.contains("zebra") && !seen.contains("quokka"), "{when}: {seen}");
    };
    check(&ws, "while it follows", cx);
    keys(cx, "enter");
    assert_eq!(load().unwrap().get(from).unwrap().blocks[0].text.text, "zebrafish quokka", "the link shows it to him");
    check(&ws, "settled, with its link", cx);
    show(&ws, from, cx);
    keys(cx, "cmd-a");
    check(&ws, "the link selected", cx);
    show(&ws, first, cx);
    check(&ws, "left", cx);
}

/// A link to a locked note in the first line: its name isn't in the title.
#[gpui::test]
fn a_link_to_a_locked_note_isnt_in_a_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-locked-link");
    let (ws, cx) = open(cx);
    let locked = older(&ws, "Hidden diary", "x", cx);
    persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[locked], true).unwrap());
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(locked).unwrap().to_string());
    let id = older(&ws, "", &format!("See [[{slug}|Hidden diary]] today"), cx);
    show(&ws, id, cx);
    let end = text(&ws, cx)[0].len();
    caret(&ws, 0, end, cx);
    typed(cx, "!");
    assert_eq!(title(&ws, id, cx), "See today!");
}

/// The followed line made code: the words are there, and so is the name.
#[gpui::test]
fn it_stays_when_its_line_becomes_code(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-to-code");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    typed(cx, "Config");
    let id = current(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.doc.blocks[0].kind = BlockKind::Code { lang: None };
            ed.core.touch();
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(title(&ws, id, cx), "Config");
}

fn ai(ws: &Ws, tool: &str, args: serde_json::Value, cx: &mut VisualTestContext) -> String {
    let out = ws.update(cx, |ws, cx| ws.apply_tool_call(tool, &args, crate::mcp::Asked::Yes, cx));
    cx.run_until_parked();
    match out {
        Ok(crate::mcp::Outcome::Done(v)) => v[0]["text"].as_str().unwrap().to_string(),
        other => panic!("{other:?}"),
    }
}

/// The AI writes in a note a round has just given a title: that stays.
#[gpui::test]
fn the_ais_words_dont_write_over_a_stored_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-ai-stored");
    let (ws, cx) = open(cx);
    for automatic in [true, false] {
        let id = older(&ws, "", "abc", cx);
        show(&ws, id, cx);
        if automatic {
            caret(&ws, 0, 3, cx);
            typed(cx, "d");
        }
        title_on_disk(id, "Given");
        let said = ai(&ws, "append_to_note", serde_json::json!({ "id_or_slug": format!("id:{}", id.0), "markdown": "more" }), cx);
        assert_eq!(title(&ws, id, cx), "Given", "automatic: {automatic}");
        assert!(!said.contains("no title"), "{said}");
    }
}

/// The AI names an untitled note it writes in, and its Undo takes words
/// and title back; not while a person types that note's title.
#[gpui::test]
fn the_ai_names_the_open_note_and_undo_takes_it_back(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-ai-open");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "First words", cx);
    show(&ws, id, cx);
    let args = serde_json::json!({ "id_or_slug": format!("id:{}", id.0), "markdown": "more" });
    ai(&ws, "append_to_note", args.clone(), cx);
    assert_eq!(title(&ws, id, cx), "First words");
    assert_eq!(text(&ws, cx), ["First words", "more"]);
    ws.update(cx, |ws, cx| ws.undo_ai_action(cx)).expect("one action");
    cx.run_until_parked();
    assert_eq!((title(&ws, id, cx), text(&ws, cx)), (String::new(), vec!["First words".to_string()]));
    ws.update_in(cx, |ws, window, cx| ws.start_rename(id, None, window, cx));
    cx.run_until_parked();
    typed(cx, "Mine");
    ai(&ws, "append_to_note", args, cx);
    let other = older(&ws, "Other", "x", cx);
    show(&ws, other, cx);
    assert_eq!(title(&ws, id, cx), "Mine");
}

/// What the AI adds to the line a title follows isn't in it, also when
/// it's undone and redone.
#[gpui::test]
fn the_ais_words_in_the_followed_line_arent_in_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-ai-line");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    typed(cx, "Plan");
    let id = current(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.run_command("edit.insert_at_cursor", &serde_json::json!({ "markdown": " for June" }), crate::app::commands::By::Ai, window, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(text(&ws, cx), ["Plan for June"]);
    keys(cx, "cmd-z");
    assert_eq!(text(&ws, cx), ["Plan"]);
    keys(cx, "cmd-shift-z");
    assert_eq!(text(&ws, cx), ["Plan for June"]);
    assert_eq!(title(&ws, id, cx), "Plan");
    // All of it undone, then redone.
    for _ in 0..8 {
        keys(cx, "cmd-z");
    }
    assert_eq!((title(&ws, id, cx), text(&ws, cx).concat()), (String::new(), String::new()));
    for _ in 0..8 {
        keys(cx, "cmd-shift-z");
    }
    assert_eq!(text(&ws, cx), ["Plan for June"]);
    assert_eq!(title(&ws, id, cx), "Plan");
}

/// A round stored a title and new text for an untitled note, and the AI
/// writes in another before this window has either: both stay.
#[gpui::test]
fn a_call_on_another_note_keeps_what_a_round_stored(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-ai-other");
    let (ws, cx) = open(cx);
    let id = older(&ws, "", "old words", cx);
    let other = older(&ws, "Other", "x", cx);
    show(&ws, other, cx);
    let mut disk = load().unwrap();
    disk.set_title(id, "Given");
    disk.get_mut(id).unwrap().blocks[0].text = RichText::plain("the phone's words");
    learning_skills_store::save_changes_in(&persistence::open().unwrap(), &mut disk, 1).unwrap();
    ai(&ws, "append_to_note", serde_json::json!({ "id_or_slug": format!("id:{}", other.0), "markdown": "more" }), cx);
    let stored = load().unwrap();
    let doc = stored.get(id).unwrap();
    assert_eq!((doc.title.text.as_str(), doc.blocks[0].text.text.as_str()), ("Given", "the phone's words"));
}

/// The same while the slash menu is open, and what's typed after it isn't
/// its name.
#[gpui::test]
fn it_stays_when_its_line_becomes_code_with_the_menu_open(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-menu-code");
    let (ws, cx) = open(cx);
    new_text(&ws, cx);
    typed(cx, "Config");
    let id = current(&ws, cx);
    typed(cx, " /code");
    // With the menu still open: the title waits for its end.
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.set_kind(BlockKind::Code { lang: None });
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(title(&ws, id, cx), "Config");
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let mut b = Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Text);
            b.text = RichText::plain("notes");
            ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: 5 }));
            ed.core.doc.blocks.push(b);
            ed.core.touch();
            cx.notify();
        })
    });
    cx.run_until_parked();
    typed(cx, "x");
    assert_eq!(title(&ws, id, cx), "Config");
}

/// Another note moved above it before the round is over here: its row is
/// written for its place, and the stored title stays.
#[gpui::test]
fn a_move_beside_it_keeps_a_stored_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("auto-title-moved");
    let (ws, cx) = open(cx);
    for automatic in [true, false] {
        let id = older(&ws, "", "abc", cx);
        let below = older(&ws, "Below", "x", cx);
        show(&ws, id, cx);
        if automatic {
            caret(&ws, 0, 3, cx);
            typed(cx, "d");
        }
        show(&ws, below, cx);
        title_on_disk(id, "Given");
        ws.update(cx, |ws, cx| {
            let at = ws.lib(cx).roots().iter().position(|&d| d == id).unwrap();
            ws.shared.update(cx, |sh, _| sh.library.move_doc(below, None, at));
            ws.persist_structure(cx);
        });
        cx.run_until_parked();
        assert_eq!(load().unwrap().get(id).unwrap().title.text, "Given", "automatic: {automatic}");
        assert_eq!(title(&ws, id, cx), "Given", "automatic: {automatic}");
    }
}
