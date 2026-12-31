//! Print, up to macOS's own window, which no test opens.
use super::*;
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    MADE.with(|m| m.borrow_mut().take());
    (ws, cx)
}

fn made() -> Option<String> {
    MADE.with(|m| m.borrow_mut().take())
}

/// The icon beside ⋯ prints the note with what was typed a moment ago,
/// not saved yet, and what's locked from the AI too; ⌘P does the same.
#[gpui::test]
fn it_prints_what_is_on_screen_now(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("print");
    let (ws, cx) = open(cx);
    let id = ws.read_with(cx, |ws, _| ws.current.unwrap());
    crate::persistence::with_conn(|c| crate::ai_lock::set_locked_in(c, &[id], true).unwrap());
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let b = ed.core.doc.blocks[0].id;
            ed.core.sel = Some(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: b, offset: 0 }));
            ed.core.insert("SYNC TEST just typed ");
        });
    });
    let (print, more) = (cx.debug_bounds("ed-print").expect("the icon"), cx.debug_bounds("ed-opts").unwrap());
    assert_eq!((print.size, print.top()), (more.size, more.top()));
    assert!(print.right() <= more.left(), "beside it");
    cx.simulate_click(print.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(made().expect("a page").contains("SYNC TEST just typed"));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("cmd-p");
    cx.run_until_parked();
    assert!(made().is_some(), "\u{2318}P");
    assert!(!BUSY.get());
}

/// With no note open the icon is there and does nothing.
#[gpui::test]
fn with_no_note_it_is_off(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("print-none");
    let (ws, cx) = open(cx);
    ws.update(cx, |ws, cx| {
        ws.current = None;
        cx.notify();
    });
    cx.run_until_parked();
    if let Some(b) = cx.debug_bounds("ed-print") {
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
    assert!(made().is_none());
}

/// The folder is this user's alone and goes by itself; one left by a run
/// that's gone goes at the next start, a running one's and others' stay.
#[test]
fn nothing_is_left_behind() {
    use std::os::unix::fs::PermissionsExt;
    let temp = std::env::temp_dir().join(format!("lsa-print-test-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let f = Folder::new(&temp).unwrap();
    std::fs::write(f.page(), "%PDF").unwrap();
    let at = f.0.clone();
    assert_eq!(at.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    let gone = temp.join(format!("{PREFIX}{}-x", i32::MAX));
    let other = temp.join("somebody-elses");
    std::fs::create_dir_all(gone.join("in")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    sweep(&temp);
    assert!(at.exists() && other.exists() && !gone.exists());
    drop(f);
    assert!(!at.exists());
    let _ = std::fs::remove_dir_all(&temp);
}
