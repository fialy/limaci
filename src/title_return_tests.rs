//! Return in a new note's title: the caret goes to the start of its text
//! and is seen there, and the next letters land in it. By real key
//! presses, for every way to make a note, with Vim keys off and on.

use crate::app::Workspace;
use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px};
use learning_skills_core::DocId;
use learning_skills_core::editor::vim::Mode;

fn open<'a>(cx: &'a mut TestAppContext, name: &str, vim: bool) -> (crate::persistence::TestDir, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = crate::persistence::TestDir::new(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    if vim {
        crate::persistence::write_meta(crate::editor::vim::META_KEY, "1");
    }
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).vim.on), vim);
    (dir, ws, cx)
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

fn typed(cx: &mut VisualTestContext, t: &str) {
    cx.simulate_input(t);
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

/// The open note's title, and its blocks' text as saved.
fn note(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, Vec<String>) {
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    let lib = crate::persistence::load().expect("the temporary library");
    let d = lib.get(id).expect("saved");
    (d.title.text.clone(), d.blocks.iter().map(|b| b.text.text.clone()).collect())
}

/// The caret is in the shown note's text, and drawn.
fn caret_shows(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.editor.focus_handle(cx).is_focused(window), "the text has the keys");
        let ed = ws.editor.read(cx);
        assert_eq!(ed.core.sel.map(|s| s.caret.offset), Some(0), "at the start");
        assert!(ed.caret_bounds().is_some(), "a line to draw the caret on");
    });
}

/// A new note is up with the keys in its title: a title, Return, letters.
fn title_return_letters(ws: &Entity<Workspace>, cx: &mut VisualTestContext, vim: bool) {
    typed(cx, "My new title");
    keys(cx, "enter");
    caret_shows(ws, cx);
    if vim {
        assert!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).vim.mode == Mode::Insert), "typing at once");
    }
    typed(cx, "hello");
    assert_eq!(note(ws, cx), ("My new title".into(), vec!["hello".into()]), "no extra line");
    if vim {
        keys(cx, "escape u");
    } else {
        keys(cx, "cmd-z");
    }
    let (title, text) = note(ws, cx);
    assert_eq!((title.as_str(), text.concat().as_str()), ("My new title", ""), "undone");
    keys(cx, if vim { "ctrl-r" } else { "cmd-shift-z" });
    assert_eq!(note(ws, cx), ("My new title".into(), vec!["hello".into()]), "and again");
}

fn each_way(cx: &mut TestAppContext, name: &str, vim: bool, start: impl Fn(&Entity<Workspace>, &mut VisualTestContext)) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, name, vim);
    start(&ws, cx);
    title_return_letters(&ws, cx, vim);
}

#[gpui::test]
fn new_tab_by_its_key(cx: &mut TestAppContext) {
    each_way(cx, "return-cmd-t", false, |_, cx| keys(cx, "cmd-t"));
}

#[gpui::test]
fn new_tab_by_its_key_with_vim(cx: &mut TestAppContext) {
    each_way(cx, "return-cmd-t-vim", true, |_, cx| keys(cx, "cmd-t"));
}

#[gpui::test]
fn new_tab_by_plus(cx: &mut TestAppContext) {
    each_way(cx, "return-plus", false, |_, cx| click(cx, "tab-new-0"));
}

#[gpui::test]
fn new_tab_by_plus_with_vim(cx: &mut TestAppContext) {
    each_way(cx, "return-plus-vim", true, |_, cx| click(cx, "tab-new-0"));
}

#[gpui::test]
fn new_note_by_its_key(cx: &mut TestAppContext) {
    each_way(cx, "return-cmd-n", false, |_, cx| keys(cx, "cmd-n"));
}

#[gpui::test]
fn new_note_by_its_key_with_vim(cx: &mut TestAppContext) {
    each_way(cx, "return-cmd-n-vim", true, |_, cx| keys(cx, "cmd-n"));
}

#[gpui::test]
fn new_child_by_its_key(cx: &mut TestAppContext) {
    each_way(cx, "return-child", false, |_, cx| keys(cx, "alt-cmd-n"));
}

#[gpui::test]
fn new_child_by_its_key_with_vim(cx: &mut TestAppContext) {
    each_way(cx, "return-child-vim", true, |_, cx| keys(cx, "alt-cmd-n"));
}

/// Two groups, the keys in the second: its own text gets them.
fn second_group(ws: &Entity<Workspace>, cx: &mut VisualTestContext, key: &str) {
    ws.update_in(cx, |ws, window, cx| {
        let first = ws.current.unwrap();
        ws.open_to_the_right(first, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.focused), 1);
    keys(cx, key);
}

#[gpui::test]
fn in_the_second_group(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "return-second", false);
    second_group(&ws, cx, "cmd-t");
    title_return_letters(&ws, cx, false);
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.focused), 1);
    keys(cx, "cmd-n");
    title_return_letters(&ws, cx, false);
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.focused), 1);
}

#[gpui::test]
fn in_the_second_group_with_vim(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "return-second-vim", true);
    second_group(&ws, cx, "cmd-t");
    title_return_letters(&ws, cx, true);
    keys(cx, "escape");
    keys(cx, "cmd-n");
    title_return_letters(&ws, cx, true);
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.focused), 1);
}

/// Return in the page's empty title, and a click on the empty page.
fn from_the_empty_page(cx: &mut TestAppContext, name: &str, vim: bool, by_click: bool) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, name, vim);
    let n = ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    keys(cx, "cmd-t");
    if by_click {
        let pane = cx.debug_bounds("pane-0").unwrap();
        cx.simulate_click(point(pane.center().x, pane.bottom() - px(10.)), Modifiers::none());
        cx.run_until_parked();
    } else {
        keys(cx, "enter");
    }
    caret_shows(&ws, cx);
    assert_eq!(ws.read_with(cx, |ws, cx| (ws.current, ws.lib(cx).len())), (None, n), "no note yet");
    typed(cx, "hello");
    // Its first line names it (`auto_title`).
    assert_eq!(note(&ws, cx), ("hello".into(), vec!["hello".into()]));
}

#[gpui::test]
fn return_in_the_pages_empty_title(cx: &mut TestAppContext) {
    from_the_empty_page(cx, "return-empty", false, false);
}

#[gpui::test]
fn return_in_the_pages_empty_title_with_vim(cx: &mut TestAppContext) {
    from_the_empty_page(cx, "return-empty-vim", true, false);
}

#[gpui::test]
fn a_click_on_the_empty_page(cx: &mut TestAppContext) {
    from_the_empty_page(cx, "return-click", false, true);
}

/// The caret's line in an empty note is only drawn: nothing is saved for
/// it before something is typed.
#[gpui::test]
fn the_empty_line_isnt_an_edit(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "return-no-edit", false);
    keys(cx, "cmd-n");
    typed(cx, "Only a title");
    keys(cx, "enter");
    caret_shows(&ws, cx);
    assert_eq!(note(&ws, cx), ("Only a title".into(), vec![]));
}

/// Return in an existing note's title: as before, the text has the keys,
/// the caret where it was, and Vim stays in Normal.
#[gpui::test]
fn an_existing_note_keeps_its_caret_and_mode(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "return-existing", true);
    let id: DocId = ws.read_with(cx, |ws, _| ws.current).unwrap();
    let sel = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(id, None, window, cx));
    cx.run_until_parked();
    typed(cx, "x");
    keys(cx, "enter");
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.editor.focus_handle(cx).is_focused(window));
        assert_eq!(ws.editor.read(cx).core.sel, sel);
        assert!(ws.editor.read(cx).vim.mode == Mode::Normal);
    });
}

/// A picture into a new note with no text yet takes the empty line's
/// place: dropped below it or above it, or pasted.
fn picture_in_an_empty_note(cx: &mut TestAppContext, name: &str, drop_at: Option<f32>) {
    let _look = crate::design::theme_tests::hold_look();
    let (dir, ws, cx) = open(cx, name, false);
    let file = dir.0.join("sync-test.png");
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).save(&file).unwrap();
    let files = gpui::ExternalPaths(vec![file].into());
    keys(cx, "cmd-n");
    typed(cx, "With a picture");
    keys(cx, "enter");
    caret_shows(&ws, cx);
    if let Some(dy) = drop_at {
        let line = ws.read_with(cx, |ws, cx| ws.editor.read(cx).caret_bounds()).unwrap();
        let at = point(line.left() + px(20.), line.center().y + px(dy));
        // GPUI takes no drop while the last input was a key.
        cx.simulate_mouse_move(at, None, Modifiers::none());
        cx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths: files });
        cx.simulate_event(gpui::FileDropEvent::Pending { position: at });
        cx.run_until_parked();
        assert!(cx.debug_bounds("drop-line").is_some(), "over the note");
        cx.simulate_event(gpui::FileDropEvent::Submit { position: at });
    } else {
        cx.write_to_clipboard(gpui::ClipboardItem { entries: vec![gpui::ClipboardEntry::ExternalPaths(files)] });
        keys(cx, "cmd-v");
    }
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        let blocks = &ws.editor.read(cx).core.doc.blocks;
        assert!(matches!(blocks[0].kind, learning_skills_core::BlockKind::Image { .. }), "no line above it: {blocks:?}");
        assert!(blocks.len() <= 2 && blocks[1..].iter().all(|b| b.text.text.is_empty()), "only a line to go on in: {blocks:?}");
    });
}

#[gpui::test]
fn a_picture_dropped_below_the_empty_line(cx: &mut TestAppContext) {
    picture_in_an_empty_note(cx, "return-drop-below", Some(6.));
}

#[gpui::test]
fn a_picture_dropped_above_the_empty_line(cx: &mut TestAppContext) {
    picture_in_an_empty_note(cx, "return-drop-above", Some(-6.));
}

#[gpui::test]
fn a_picture_pasted_in_the_empty_line(cx: &mut TestAppContext) {
    picture_in_an_empty_note(cx, "return-paste", None);
}
