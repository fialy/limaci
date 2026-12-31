//! The keys for Back, Forward, Italic and the panels at the sides.

use crate::app::Workspace;
use crate::leader_keys_tests::open;
use crate::shortcuts_tests::drawn;
use crate::test_keys::{press, press_command};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{BlockId, DocId, Pos, Sel};

/// A then B opened in the one tab, the keys in the note.
fn a_then_b(ws: &Entity<Workspace>, a: DocId, cx: &mut VisualTestContext) -> DocId {
    let b = ws.update_in(cx, |ws, window, cx| {
        let b = ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST B", Some(a)).unwrap());
        ws.open(b, window, cx);
        ws.refocus_editor(window, cx);
        b
    });
    cx.run_until_parked();
    b
}

fn current(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<DocId> {
    ws.read_with(cx, |ws, _| ws.current)
}

/// Each new key is bound to its one action in its own context and to
/// nothing else anywhere, so it shadows nothing and nothing shadows
/// it (gpui: the deepest context wins, then the last bound).
#[gpui::test]
fn each_new_key_is_bound_once_to_its_own_action(cx: &mut TestAppContext) {
    let (_dir, _ws, _, cx) = open(cx, "nav-keys-bound");
    fn bound(keys: &'static str, cx: &mut VisualTestContext) -> Vec<(String, String)> {
        let stroke = gpui::Keystroke::parse(keys).unwrap();
        let mut all: Vec<(String, String)> = cx.update(|_, cx| {
            cx.all_bindings_for_input(&[stroke]).into_iter().map(|b| (b.action().name().to_string(), b.predicate().map(|p| p.to_string()).unwrap_or_default())).collect()
        });
        all.sort();
        all
    }
    let own = |action: &str, contexts: &[&str]| -> Vec<(String, String)> { contexts.iter().map(|c| (action.to_string(), c.to_string())).collect() };
    assert_eq!(bound("cmd-i", cx), own("editor::Italic", &["Editor", crate::editor::vim::CONTEXT]), "Italic, in a note, with and without Vim");
    assert_eq!(bound("cmd-[", cx), own("workspace::NavBack", &["Workspace"]));
    assert_eq!(bound("cmd-]", cx), own("workspace::NavForward", &["Workspace"]));
    assert_eq!(bound("cmd-shift-l", cx), own("workspace::ToggleSidebar", &["Workspace"]));
    assert_eq!(bound("cmd-shift-r", cx), own("workspace::ToggleSubtree", &["Workspace"]));
    assert!(bound("cmd-o", cx).is_empty(), "what was Back's key does nothing");
    // The keys beside them stay what they were.
    assert_eq!(bound("cmd-l", cx), own("editor::AskAboutSelection", &["Editor", crate::editor::vim::CONTEXT]));
    assert_eq!(bound("cmd-alt-l", cx), own("workspace::FocusSidebar", &["Workspace"]));
    assert_eq!(bound("cmd-alt-r", cx), own("workspace::FocusRightPanel", &["Workspace"]));
    assert_eq!(bound("cmd-shift-i", cx), own("workspace::ToggleLive", &["Workspace"]));
    assert_eq!(bound("ctrl-o", cx), own("vim::CtrlO", &[crate::editor::vim::CONTEXT]), "Vim's own back");
    assert_eq!(bound("ctrl-i", cx), own("vim::CtrlI", &[crate::editor::vim::CONTEXT]), "Vim's own forward");
    cx.update(|_, cx| {
        let key = |id: &str| crate::shortcuts::key_of_command(id, None, cx).map(|k| k.to_string());
        assert_eq!(key("nav.back"), drawn("cmd-["));
        assert_eq!(key("nav.forward"), drawn("cmd-]"));
        assert_eq!(key("panel.sidebar"), drawn("cmd-shift-l"));
        assert_eq!(key("panel.subtree"), drawn("cmd-shift-r"));
    });
}

#[gpui::test]
fn italics_key_makes_the_selection_italic_with_and_without_vim(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "nav-keys-italic");
    assert_eq!(cx.update(|_, cx| crate::shortcuts::key_of(&crate::editor::Italic, cx)).map(|k| k.to_string()), drawn("cmd-i"));
    for vim in [false, true] {
        ws.update_in(cx, |ws, window, cx| {
            ws.editor.update(cx, |ed, cx| {
                ed.set_vim(vim, false, cx);
                let caret = Pos { block: BlockId(500), offset: if vim { 0 } else { 4 } };
                ed.core.sel = Some(Sel { anchor: Pos { block: BlockId(500), offset: 0 }, caret });
            });
            ws.refocus_editor(window, cx);
        });
        cx.run_until_parked();
        if vim {
            // The same four letters, selected in Visual.
            cx.simulate_keystrokes("v l l l");
            cx.run_until_parked();
        }
        let italic = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
            let text = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[0].text.clone());
            (text.all_marks(0..4, |m| m.italic), text.all_marks(4..9, |m| !m.italic))
        };
        let before = ws.read_with(cx, |ws, _| ws.current);
        press(cx, &crate::editor::Italic);
        assert_eq!(italic(&ws, cx), (true, true), "vim {vim}: the selection is italic, and nothing else");
        assert_eq!(ws.read_with(cx, |ws, _| ws.current), before, "vim {vim}: it goes nowhere");
        press(cx, &crate::editor::Italic);
        assert_eq!(italic(&ws, cx).0, false, "vim {vim}: and off again");
    }
}

#[gpui::test]
fn backs_and_forwards_keys_go_back_and_forward(cx: &mut TestAppContext) {
    let (_dir, ws, a, cx) = open(cx, "nav-keys-nav");
    let b = a_then_b(&ws, a, cx);
    assert_eq!(current(&ws, cx), Some(b));
    press_command(cx, "nav.back");
    assert_eq!(current(&ws, cx), Some(a), "back: A");
    press_command(cx, "nav.forward");
    assert_eq!(current(&ws, cx), Some(b), "forward: B");
    // The keys themselves, as he presses them.
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(a), "\u{201C}cmd-[\u{201D}: back");
    cx.simulate_keystrokes("cmd-]");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(b), "\u{201C}cmd-]\u{201D}: forward");
}
