//! Vim's leader in the app (vim-leader-keys.md, step 1): Space in Normal
//! mode waits for the next key, however long, and after a pause lists them
//! (`editor::leader_list`), through GPUI's test clock; a finished sequence does its table row's command.

use crate::app::Workspace;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Pos, RichText, Sel};
use std::time::Duration;

/// A window on "SYNC TEST A" in Vim's Normal mode, the caret at its
/// start.
pub(crate) fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (crate::persistence::TestDir, Entity<Workspace>, DocId, &'a mut VisualTestContext) {
    let dir = crate::persistence::TestDir::new(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    let a = ws.update_in(cx, |ws, window, cx| {
        let a = ws.shared.update(cx, |sh, _| {
            let lib = &mut sh.library;
            let a = lib.create_note("SYNC TEST A", None).unwrap();
            let mut first = Block::new(BlockId(500), BlockKind::Text);
            first.text = RichText::plain("SYNC TEST");
            lib.get_mut(a).unwrap().blocks = vec![first];
            crate::persistence::save_changes(lib);
            a
        });
        ws.open(a, window, cx);
        a
    });
    cx.run_until_parked();
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.set_vim(true, false, cx);
            ed.core.sel = Some(Sel::caret(Pos { block: BlockId(500), offset: 0 }));
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    (dir, ws, a, cx)
}

fn caret(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel.unwrap().caret.offset)
}

fn wait(ms: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn typed(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).vim.leader_typed().map(str::to_string))
}

/// The list's keys, if it shows.
fn listed(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    let rows = ws.read_with(cx, |ws, cx| ws.editor.read(cx).leader_rows());
    assert_eq!(rows.is_some(), cx.debug_bounds("leader-list").is_some(), "drawn as it says");
    rows.map(|r| r.into_iter().map(|(keys, _)| keys).collect())
}

fn text(ws: &Entity<Workspace>, a: DocId, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.lib(cx).get(a).unwrap().blocks[0].text.text.clone())
}

/// However long between them, Space z c is `␣zc`: a new note under this one.
#[gpui::test]
fn a_sequence_finished_after_a_long_pause_still_runs(cx: &mut TestAppContext) {
    let (_dir, ws, a, cx) = open(cx, "leader-slow");
    cx.simulate_keystrokes("space");
    wait(20_000, cx);
    assert_eq!((caret(&ws, cx), typed(&ws, cx).as_deref()), (0, Some("")), "no step right");
    cx.simulate_keystrokes("z");
    wait(20_000, cx);
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).children(a).len()), 1, "a child of A was made");
    assert_eq!(text(&ws, a, cx), "SYNC TEST", "A untouched on the way");
}

/// A slow ␣zD asks to delete the note. It was: `D` after the time ran out
/// deleted the rest of the line.
#[gpui::test]
fn a_slow_space_z_d_asks_and_never_deletes_text(cx: &mut TestAppContext) {
    let (_dir, ws, a, cx) = open(cx, "leader-slow-delete");
    for k in ["space", "z", "shift-d"] {
        wait(2_000, cx);
        cx.simulate_keystrokes(k);
    }
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "it asks");
    assert_eq!(text(&ws, a, cx), "SYNC TEST");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(text(&ws, a, cx), "SYNC TEST");
}

/// The list shows after 200 ms without a key, so not to a fast typist; it
/// narrows with each key, Backspace widens it again, Escape ends it, and
/// the note keeps the keys throughout.
#[gpui::test]
fn the_next_keys_show_after_a_pause(cx: &mut TestAppContext) {
    let (_dir, ws, a, cx) = open(cx, "leader-list");
    for k in ["space", "z", "k"] {
        cx.simulate_keystrokes(k);
        wait(190, cx);
        assert_eq!(listed(&ws, cx), None, "typing on: never");
    }
    wait(400, cx);
    assert_eq!(listed(&ws, cx), None, "nor after it ran");
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("space");
    wait(190, cx);
    assert_eq!(listed(&ws, cx), None);
    wait(20, cx);
    let first = listed(&ws, cx).expect("the list");
    assert!(first.contains(&"e".into()) && first.contains(&"z".into()) && first.contains(&"\u{2423}".into()), "{first:?}");
    let has_keys = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.update_in(cx, |ws, window, cx| ws.editor.read(cx).focus.is_focused(window));
    assert!(has_keys(&ws, cx), "the note keeps the keys");
    cx.simulate_keystrokes("z");
    cx.run_until_parked();
    let z = listed(&ws, cx).expect("at once, once it shows");
    assert!(z.contains(&"D".into()) && !z.contains(&"e".into()), "{z:?}");
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(listed(&ws, cx), Some(first));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!((listed(&ws, cx), typed(&ws, cx)), (None, None));
    assert!(has_keys(&ws, cx));
    assert_eq!((caret(&ws, cx), text(&ws, a, cx)), (0, "SYNC TEST".into()));
    // The next one waits its own 200 ms.
    cx.simulate_keystrokes("space");
    wait(190, cx);
    assert_eq!(listed(&ws, cx), None);
}

/// The list is clear of the cursor's line, wherever that is.
#[gpui::test]
fn the_list_is_off_the_cursors_line(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-line");
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.doc.blocks = (0..60).map(|i| {
                let mut b = Block::new(BlockId(600 + i), BlockKind::Text);
                b.text = RichText::plain("SYNC TEST line");
                b
            }).collect();
            ed.core.sel = Some(Sel::caret(Pos { block: BlockId(600), offset: 0 }));
            cx.notify();
        })
    });
    cx.run_until_parked();
    for _ in 0..12 {
        cx.simulate_keystrokes("3 j space");
        wait(210, cx);
        let card = cx.debug_bounds("leader-list").expect("the list");
        let line = ws.read_with(cx, |ws, cx| ws.editor.read(cx).cursor_line()).expect("the cursor");
        assert!(card.bottom() <= line.top() || card.top() >= line.bottom(), "{card:?} over {line:?}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    // Scrolled under the card: it's placed again.
    cx.simulate_keystrokes("space");
    wait(210, cx);
    for dy in [-40., -40., -40., 40., 40., 40., 40., 40., 40.] {
        cx.simulate_event(gpui::ScrollEvent { position: gpui::point(gpui::px(500.), gpui::px(300.)), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(dy))), ..Default::default() });
        wait(500, cx);
        let card = cx.debug_bounds("leader-list").expect("the list");
        if let Some(line) = ws.read_with(cx, |ws, cx| ws.editor.read(cx).cursor_line()) {
            assert!(card.bottom() <= line.top() || card.top() >= line.bottom(), "{card:?} over {line:?}, scrolled {dy}");
        }
    }
    // The window made shorter in one step, the cursor's line where it was.
    cx.simulate_keystrokes("escape g g space");
    wait(210, cx);
    let line = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).cursor_line()).expect("the cursor");
    let (before, was) = (line(cx), cx.debug_bounds("leader-list").expect("the list"));
    let size = cx.update(|window, _| window.viewport_size());
    let short = was.bottom() - gpui::px(60.);
    cx.simulate_resize(gpui::size(size.width, short));
    wait(500, cx);
    assert_eq!(line(cx), before, "the line stayed");
    let card = cx.debug_bounds("leader-list").expect("the list");
    assert!(card.bottom() <= short, "{card:?} below a window {short:?} high");
}

/// A click (in the note, or on something that takes no keys), the keys
/// going elsewhere, another app, another note, Vim turned off and on:
/// each ends the sequence, and `D` after it finishes nothing.
#[gpui::test]
fn what_else_ends_a_sequence(cx: &mut TestAppContext) {
    let (_dir, ws, a, cx) = open(cx, "leader-ends");
    let b = ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST B", None).unwrap()));
    type End = fn(&Entity<Workspace>, DocId, &mut VisualTestContext);
    let press = |at: gpui::Point<gpui::Pixels>, cx: &mut VisualTestContext| cx.simulate_mouse_down(at, gpui::MouseButton::Left, gpui::Modifiers::default());
    let ends: &[(&str, End)] = &[
        ("the keys to the sidebar", |_, _, cx| cx.simulate_keystrokes("cmd-alt-l")),
        ("search", |_, _, cx| cx.simulate_keystrokes("cmd-k")),
        ("another app", |_, _, cx| cx.deactivate_window()),
        ("another note", |ws, b, cx| ws.update_in(cx, |ws, window, cx| ws.open(b, window, cx))),
        ("Vim off and on", |_, _, cx| {
            cx.dispatch_action(crate::editor::vim::ToggleVim);
            cx.dispatch_action(crate::editor::vim::ToggleVim);
        }),
    ];
    for shown in [false, true] {
        for (what, end) in ends {
            ws.update_in(cx, |ws, window, cx| {
                window.activate_window();
                if ws.search.open {
                    crate::search_overlay::close_search(ws, window, cx);
                }
                ws.open(a, window, cx);
                ws.refocus_editor(window, cx);
            });
            cx.run_until_parked();
            cx.simulate_keystrokes("space z");
            if shown {
                wait(300, cx);
            }
            assert_eq!(typed(&ws, cx).as_deref(), Some("z"), "{what}");
            end(&ws, b, cx);
            cx.run_until_parked();
            assert_eq!((typed(&ws, cx), listed(&ws, cx)), (None, None), "{what}");
        }
        for at in [gpui::point(gpui::px(500.), gpui::px(300.)), gpui::point(gpui::px(3.), gpui::px(500.))] {
            ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("space z");
            wait(if shown { 300 } else { 0 }, cx);
            assert_eq!(typed(&ws, cx).as_deref(), Some("z"));
            press(at, cx);
            cx.run_until_parked();
            assert_eq!((typed(&ws, cx), listed(&ws, cx)), (None, None), "a click at {at:?}");
            cx.simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::default());
        }
    }
    assert!(!cx.has_pending_prompt());
    assert_eq!(text(&ws, a, cx), "SYNC TEST");
}

/// In Visual, Escape ends the sequence and keeps the selection; a second
/// one leaves Visual.
#[gpui::test]
fn escape_in_visual_ends_only_the_sequence(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-visual");
    let visual = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).vim.is_visual());
    cx.simulate_keystrokes("v l space escape");
    cx.run_until_parked();
    assert_eq!((typed(&ws, cx), visual(cx)), (None, true));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!visual(cx));
}

/// A row that runs one of the app's commands runs it from the catalog, as
/// its menu item would.
#[gpui::test]
fn a_leader_row_runs_its_command_from_the_catalog(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-run");
    let was = ws.read_with(cx, |ws, _| ws.sidebar_open);
    ws.update(cx, |ws, cx| ws.editor.update(cx, |_, cx| cx.emit(crate::editor::EditorEvent::Run { id: "panel.sidebar", arg: None })));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.sidebar_open), !was, "the sidebar shown or hidden");
}

/// ␣r shows or hides the right panel, as ⌘] does (his ask on build 884).
#[gpui::test]
fn space_r_shows_and_hides_the_right_panel(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-r");
    let open = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.subtree_open);
    let was = open(&ws, cx);
    for want in [!was, was, !was] {
        cx.simulate_keystrokes("space r");
        cx.run_until_parked();
        assert_eq!(open(&ws, cx), want);
        ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    }
}

/// His Neovim's leader keys that map to commands the app has (step 2),
/// each a row of core's table, and each a command the catalog takes as
/// the row gives it.
#[test]
fn his_leader_keys_are_rows_the_catalog_takes() {
    use learning_skills_core::editor::vim::{LEADER_KEYS, LeaderDo};
    // A command id and its number; `None`: a row that does nothing.
    type Does = Option<(&'static str, Option<u32>)>;
    let want: &[(&str, Does)] = &[
        ("e", Some(("panel.sidebar", None))),
        ("r", Some(("panel.subtree", None))),
        ("fo", Some(("focus.sidebar", None))),
        ("1", Some(("tab.go", Some(1)))),
        ("2", Some(("tab.go", Some(2)))),
        ("3", Some(("tab.go", Some(3)))),
        ("q", Some(("tab.close_keep_window", None))),
        ("w", None),
        ("sg", Some(("search.open", None))),
        (" ", Some(("tab.switch_picker", None))),
        ("ar", Some(("panel.outline", None))),
        ("ft", Some(("focus.tabs", None))),
        ("s.", Some(("search.recent", None))),
        ("sf", Some(("search.titles", None))),
        ("sw", Some(("search.word", None))),
        ("sr", Some(("search.open", None))),
        ("ff", Some(("sidebar.reveal_open", None))),
        ("v", Some(("pane.open_right", None))),
        ("zp", Some(("ai.ask_about", None))),
        ("zm", Some(("note.move_picker", None))),
        ("zD", Some(("note.delete", None))),
        ("zo", Some(("search.open", None))),
        ("zs", Some(("search.open", None))),
        ("zn", Some(("note.new", None))),
        ("za", Some(("focus.agent", None))),
        ("zt", Some(("panel.sidebar", None))),
    ];
    for (keys, does) in want {
        let row = LEADER_KEYS.iter().find(|k| k.keys == *keys).unwrap_or_else(|| panic!("no row for \u{2423}{keys}"));
        let got = match row.does {
            LeaderDo::Run { id, arg } => Some((id, arg)),
            LeaderDo::Nothing => None,
            LeaderDo::View(v) => panic!("\u{2423}{keys} is a view command ({v:?})"),
        };
        assert_eq!(got, *does, "\u{2423}{keys}");
        assert!(!row.title.is_empty(), "\u{2423}{keys} has a title for the list");
    }
    for k in LEADER_KEYS {
        if let LeaderDo::Run { id, arg } = k.does {
            let args = arg.map_or(serde_json::json!({}), |n| serde_json::json!({ "n": n }));
            assert!(crate::app::commands::check(id, &args, crate::app::commands::By::User).is_ok(), "\u{2423}{}: {id} {args}", k.keys);
        }
    }
}

/// A row runs its command through the keys: `␣e` the sidebar, `␣2` the
/// second tab, `␣zn` a new note; `␣w` does nothing at all.
#[gpui::test]
fn leader_rows_do_their_commands_from_the_keys(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-rows");
    let was = ws.read_with(cx, |ws, _| ws.sidebar_open);
    cx.simulate_keystrokes("space e");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.sidebar_open), !was, "␣e");

    let notes = ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    cx.simulate_keystrokes("space w");
    wait(400, cx);
    assert_eq!(caret(&ws, cx), 0, "␣w: no step right, nothing typed");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).len()), notes);

    ws.update_in(cx, |ws, window, cx| {
        let b = ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST B", None).unwrap());
        ws.open_in_new_tab(b, true, window, cx);
    });
    ws.update_in(cx, |ws, window, cx| ws.run_command("tab.go", &serde_json::json!({ "n": 1 }), crate::app::commands::By::User, window, cx)).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.tabs.active()), 0);
    assert_eq!(ws.read_with(cx, |ws, _| ws.tabs.tabs().len()), 2);
    cx.simulate_keystrokes("space 2");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.tabs.active()), 1, "␣2: the second tab");

    ws.update_in(cx, |ws, window, cx| ws.run_command("tab.go", &serde_json::json!({ "n": 1 }), crate::app::commands::By::User, window, cx)).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    let notes = ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    cx.simulate_keystrokes("space z n");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).len()), notes + 1, "␣zn: a new note");
}

fn query(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, String, bool) {
    ws.read_with(cx, |ws, cx| (ws.search.open, ws.search.query(cx), ws.search.titles_only))
}

fn close_search(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, crate::search_overlay::close_search);
    cx.run_until_parked();
}

/// `␣sf` searches titles only, `␣sg` titles and text again, `␣sw` the word
/// under the cursor, `␣s.` the recent notes (an empty query), `␣sr` the
/// last query again.
#[gpui::test]
fn leader_search_rows(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-search");
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let lib = &mut sh.library;
            let w = lib.create_note("SYNC TEST Werk", None).unwrap();
            let mut b = Block::new(BlockId(900), BlockKind::Text);
            b.text = RichText::plain("matrices");
            lib.get_mut(w).unwrap().blocks = vec![b];
            lib.create_note("SYNC TEST Matrices", None).unwrap();
        })
    });
    cx.simulate_keystrokes("space s f");
    cx.run_until_parked();
    ws.update(cx, |ws, cx| crate::search_overlay::set_query(ws, "matrices", cx));
    let titles: Vec<String> = ws.read_with(cx, |ws, _| ws.search.results.iter().map(|h| h.title.clone()).collect());
    assert_eq!(titles, ["SYNC TEST Matrices"], "␣sf: titles only");
    assert!(query(&ws, cx).2);
    close_search(&ws, cx);

    cx.simulate_keystrokes("space s r");
    cx.run_until_parked();
    assert_eq!(query(&ws, cx), (true, "matrices".into(), false), "␣sr: the last query, titles and text");
    assert_eq!(ws.read_with(cx, |ws, _| ws.search.results.len()), 2);
    close_search(&ws, cx);

    cx.simulate_keystrokes("space s w");
    cx.run_until_parked();
    assert_eq!(query(&ws, cx), (true, "SYNC".into(), false), "␣sw: the word under the cursor");
    close_search(&ws, cx);

    cx.simulate_keystrokes("space s .");
    cx.run_until_parked();
    assert_eq!(query(&ws, cx), (true, String::new(), false), "␣s.: the recent notes");
}

/// `␣ff` shows the open note in the sidebar, `␣v` opens it to the right,
/// `␣zp` asks the AI about it, `␣zm` opens Move to…, and `␣zD` deletes it
/// only after asking.
#[gpui::test]
fn leader_note_rows(cx: &mut TestAppContext) {
    let (_dir, ws, a, cx) = open(cx, "leader-note");
    let (b, b1) = ws.update_in(cx, |ws, window, cx| {
        let (b, b1) = ws.shared.update(cx, |sh, _| {
            let b = sh.library.create_note("SYNC TEST B", Some(a)).unwrap();
            let b1 = sh.library.create_note("SYNC TEST B1", Some(b)).unwrap();
            sh.collapsed.insert(a);
            sh.collapsed.insert(b);
            (b, b1)
        });
        ws.sidebar_open = false;
        ws.open(b1, window, cx);
        ws.refocus_editor(window, cx);
        (b, b1)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("space f f");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.sidebar_open), "␣ff: the sidebar open");
    assert!(ws.read_with(cx, |ws, cx| !ws.shared.read(cx).collapsed.contains(&a) && !ws.shared.read(cx).collapsed.contains(&b)), "its parents unfolded");

    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("space z m");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.move_picker.is_some()), "␣zm: Move to…");
    ws.update(cx, |ws, cx| {
        ws.move_picker = None;
        cx.notify();
    });

    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("space z p");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.agent_open && ws.asking_about.len() == 1), "␣zp: a chip for the note, in the AI panel");

    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("space z D");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "␣zD asks first");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(b1).is_some()), "Cancel keeps it");
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("space z D");
    cx.run_until_parked();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(b1).is_none()), "Delete deletes it");

    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    let panes = ws.read_with(cx, |ws, _| ws.panes.count());
    cx.simulate_keystrokes("space v");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.count()), panes + 1, "␣v: a pane to the right");
}

/// ⌥← and ⌥→ with the keys in the sidebar make it narrower and wider.
#[gpui::test]
fn alt_arrows_resize_the_sidebar_that_has_the_keys(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-resize");
    ws.update(cx, |ws, cx| {
        ws.sidebar_open = true;
        ws.sidebar_width = 260.;
        cx.notify();
    });
    cx.simulate_keystrokes("cmd-alt-l");
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-right");
    let wider = ws.read_with(cx, |ws, _| ws.sidebar_width);
    assert!(wider > 260., "wider: {wider}");
    cx.simulate_keystrokes("alt-left alt-left");
    let narrower = ws.read_with(cx, |ws, _| ws.sidebar_width);
    assert!(narrower < 260., "narrower: {narrower}");
    // In the note, ⌥← and ⌥→ are left as they were.
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("alt-right");
    assert_eq!(ws.read_with(cx, |ws, _| ws.sidebar_width), narrower);
}

/// ␣q closes the tab, never the window or the app (coordination,
/// 2026-12-22, after 884 quit on it): with one tab left, nothing closes
/// and it says why. ⌘W keeps closing the window on the last tab.
#[gpui::test]
fn space_q_closes_the_tab_but_never_the_window(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-q");
    ws.update_in(cx, |ws, window, cx| {
        let b = ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST B", None).unwrap());
        ws.open_in_new_tab(b, true, window, cx);
        ws.refocus_editor(window, cx);
    });
    cx.run_until_parked();
    let windows = cx.windows().len();
    assert_eq!(ws.read_with(cx, |ws, _| ws.tabs.tabs().len()), 2);
    cx.simulate_keystrokes("space q");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.tabs.tabs().len()), 1, "␣q closed a tab");
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("space q");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), windows, "the last tab: the window stays");
    assert_eq!(ws.read_with(cx, |ws, _| ws.tabs.tabs().len()), 1);
    assert_eq!(
        ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice.clone()).as_deref(),
        Some("The last tab stays open: \u{2318}W closes the window")
    );
}

/// ⇧⌘J, one slip from ⌘J, no longer switches Vim (owner, 2026-12-24); the
/// command, as Settings, still does.
#[gpui::test]
fn shift_cmd_j_leaves_vim_as_it_is(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "leader-no-vim-key");
    let vim = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).vim.on);
    assert!(vim(cx));
    cx.simulate_keystrokes("cmd-shift-j");
    cx.run_until_parked();
    assert!(vim(cx), "on stays on");
    cx.dispatch_action(crate::editor::vim::ToggleVim);
    cx.run_until_parked();
    assert!(!vim(cx), "the command switches it");
    cx.simulate_keystrokes("cmd-shift-j");
    cx.run_until_parked();
    assert!(!vim(cx), "off stays off");
}
