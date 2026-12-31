//! No recording is lost, and no block says "recording…" for good
//! (docs/tasks/recordings.md, 1.2). Never the microphone: `record` here.

use super::Take;
use crate::app::Workspace;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, RichText};
use std::cell::Cell;

thread_local! {
    /// The microphone may be used.
    static ALLOWED: Cell<bool> = const { Cell::new(true) };
    /// Recordings started, and stopped.
    static COUNT: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    /// The recorder's own time.
    pub static RECORDED: Cell<f32> = const { Cell::new(0.) };
    /// How loud the microphone is.
    pub static LEVEL: Cell<Option<f32>> = const { Cell::new(None) };
    /// How long the next take is, when it stops.
    static TAKE_LEN: Cell<f32> = const { Cell::new(12.5) };
}

struct Fake;

impl Take for Fake {
    fn stop(self: Box<Self>) -> f32 {
        COUNT.set((COUNT.get().0, COUNT.get().1 + 1));
        TAKE_LEN.get()
    }

    fn time(&self) -> f32 {
        RECORDED.get()
    }

    fn level(&self) -> Option<f32> {
        LEVEL.get()
    }
}

pub fn microphone() -> super::Mic {
    if ALLOWED.get() { super::Mic::Yes } else { super::Mic::No }
}

pub fn record(path: &std::path::Path) -> Result<Box<dyn Take>, String> {
    if !ALLOWED.get() {
        return Err("no permission".into());
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"SYNC TEST").unwrap();
    COUNT.set((COUNT.get().0 + 1, COUNT.get().1));
    Ok(Box::new(Fake))
}

/// Readable when it's finished: `record`'s file is.
pub fn clip_length(path: &std::path::Path) -> Option<f32> {
    (std::fs::read(path).ok()? == b"SYNC TEST").then_some(12.5)
}

/// Tests that share a folder's name (clip's eleven `menu-leave` ones) take
/// turns by the locks: the folder goes before the locks are let go, or the
/// next test's library was deleted under it ("database disk image is
/// malformed", seen under load).
#[test]
fn the_folder_goes_before_the_next_test_may_start() {
    let path = std::env::temp_dir().join(format!("lsk-app-{}-recording-folder-order", std::process::id()));
    let g = guard("folder-order");
    assert!(path.exists());
    let next = std::thread::spawn(move || {
        let _look = crate::design::theme_tests::hold_look();
        path.exists()
    });
    std::thread::sleep(std::time::Duration::from_millis(200));
    drop(g);
    assert!(!next.join().unwrap(), "the next test started while the folder was still there");
}

/// No guard lets its look go before its folder: a tuple drops in order,
/// so a tuple of the look, then the TestDir, removes the folder after the next
/// test may have started in it. Use `persistence::held_test_dir`, or take
/// the look first and put it last.
#[test]
fn no_guard_drops_its_lock_before_its_folder() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let look = concat!("hold_look", "(),");
    let mut bad = Vec::new();
    for f in &files {
        let text: String = std::fs::read_to_string(f).unwrap().split_whitespace().collect();
        let mut from = 0;
        while let Some(i) = text[from..].find(look) {
            let after = from + i + look.len();
            if text[after..].starts_with("crate::persistence::TestDir::new") || text[after..].starts_with("TestDir::new") {
                bad.push(f.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().display().to_string());
            }
            from = after;
        }
    }
    assert!(files.len() > 100, "the sources weren't found");
    assert!(bad.is_empty(), "the look is let go before the folder in: {bad:?}");
}

/// The microphone may not be used, until the next `guard`.
pub fn deny() {
    ALLOWED.set(false);
}

pub fn guard(name: &str) -> impl Sized + use<> {
    // The folder and the locks first (the resets below are global).
    let held = crate::persistence::held_test_dir(&format!("recording-{name}"));
    ALLOWED.set(true);
    COUNT.set((0, 0));
    TAKE_LEN.set(12.5);
    crate::app::app_windows::reset_for_test();
    crate::ai_journal::journal().entries.clear();
    held
}

pub fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

/// The block recorded into, in each note made here.
pub const B: BlockId = BlockId(501);

/// A note of two paragraphs, the second one empty, shown.
pub fn note(ws: &Entity<Workspace>, title: &str, cx: &mut VisualTestContext) -> DocId {
    let id = ws.update_in(cx, |ws, window, cx| {
        let id = ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note(title, None).unwrap();
            let mut first = Block::new(BlockId(500), BlockKind::Text);
            first.text = RichText::plain("SYNC TEST");
            sh.library.get_mut(id).unwrap().blocks = vec![first, Block::new(B, BlockKind::Text)];
            crate::persistence::save_changes(&mut sh.library);
            id
        });
        ws.open(id, window, cx);
        id
    });
    cx.run_until_parked();
    id
}

/// "/" › Audio recording in block `b` of the note shown.
pub fn start(ws: &Entity<Workspace>, b: BlockId, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.record_into(b);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

pub fn stop(b: BlockId) -> &'static str {
    Box::leak(format!("audio-stop-{}", b.0).into_boxed_str())
}

pub fn click(what: &'static str, cx: &mut VisualTestContext) {
    let b = cx.debug_bounds(what).unwrap_or_else(|| panic!("{what} isn't drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// What's in block `b` of `note`: its file's name and length, on disk as
/// in memory.
fn saved(note: DocId, b: BlockId) -> Option<(String, f32)> {
    let lib = crate::persistence::open_library().unwrap();
    lib.get(note)?.blocks.iter().find(|x| x.id == b).and_then(|x| match &x.kind {
        BlockKind::Audio { src, duration_s } => Some((src.clone(), *duration_s)),
        _ => None,
    })
}

pub fn flush(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.flush_current(cx));
    cx.run_until_parked();
}

/// Its name in the note, on disk.
fn name(note: DocId) -> String {
    let lib = crate::persistence::open_library().unwrap();
    lib.get(note).unwrap().blocks.iter().find(|x| x.id == B).unwrap().text.text.clone()
}

fn recorded(note: DocId) {
    let (src, len) = saved(note, B).expect("a recording");
    // A bare name inside audio/, the same on every device (the owner,
    // 2026-12-22), not this Mac's path.
    assert!(!src.contains('/') && src.ends_with(".m4a"), "a bare name: {src}");
    let file = super::clip_file(&src).expect("its file, in audio/");
    let n = name(note);
    assert!(n.starts_with("Recording, ") && n == format!("{} \u{b7} try 1", crate::clip_name::of_file(&file)), "named after its date, the first of its tries: {n}");
    assert_eq!(len, 12.5);
    assert!(std::fs::read(&file).is_ok(), "its file: {src}");
}

#[gpui::test]
fn stop_in_another_window_that_shows_the_note(cx: &mut TestAppContext) {
    let _g = guard("other-window");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let n = note(&a, "SYNC TEST a", acx);
    let (b, bcx) = open(&mut second);
    b.update_in(bcx, |ws, window, cx| ws.open(n, window, cx));
    start(&a, B, acx);
    bcx.run_until_parked();
    click(stop(B), bcx);
    acx.run_until_parked();
    assert_eq!(COUNT.get(), (1, 1), "stopped");
    flush(&a, acx);
    recorded(n);
    assert!(has_file(shown(&a, B, acx)) && has_file(shown(&b, B, bcx)), "both windows show it");
}

#[gpui::test]
fn quitting_saves_it(cx: &mut TestAppContext) {
    let _g = guard("quit");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    cx.cx.app.borrow_mut().shutdown();
    recorded(n);
}

#[gpui::test]
fn closing_the_last_window_saves_it(cx: &mut TestAppContext) {
    let _g = guard("close");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    drop(ws);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    recorded(n);
}

/// The new block goes away again; the one that runs is untouched.
#[gpui::test]
fn a_second_start_and_a_failed_one_leave_no_block(cx: &mut TestAppContext) {
    let _g = guard("second");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    start(&ws, BlockId(500), cx);
    flush(&ws, cx);
    assert_eq!(saved(n, BlockId(500)), None);
    assert_eq!(COUNT.get(), (1, 0), "the first runs on");
    click(stop(B), cx);
    flush(&ws, cx);
    recorded(n);
    ALLOWED.set(false);
    start(&ws, BlockId(500), cx);
    flush(&ws, cx);
    assert_eq!(saved(n, BlockId(500)), None);
}

/// An old block left as "recording…" stops nothing.
#[gpui::test]
fn a_click_on_a_stuck_block_stops_nothing(cx: &mut TestAppContext) {
    let _g = guard("stuck");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.doc.blocks[0].kind = BlockKind::Audio { src: String::new(), duration_s: 0. };
            ed.core.touch();
            cx.notify();
        })
    });
    start(&ws, B, cx);
    assert!(cx.debug_bounds("audio-elsewhere-500").is_some());
    assert!(cx.debug_bounds(stop(BlockId(500))).is_none(), "nothing to stop there");
    click("audio-elsewhere-500", cx);
    assert_eq!(COUNT.get(), (1, 0));
    click(stop(B), cx);
    flush(&ws, cx);
    recorded(n);
}

fn shown(ws: &Entity<Workspace>, b: BlockId, cx: &mut VisualTestContext) -> Option<BlockKind> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().find(|x| x.id == b).map(|x| x.kind.clone()))
}

pub fn edit(ws: &Entity<Workspace>, cx: &mut VisualTestContext, f: impl FnOnce(&mut learning_skills_core::Core)) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            f(&mut ed.core);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn has_file(kind: Option<BlockKind>) -> bool {
    matches!(kind, Some(BlockKind::Audio { src, duration_s }) if duration_s == 12.5 && !src.contains('/') && super::clip_file(&src).is_some())
}

pub fn notice(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice.clone().unwrap_or_default())
}

/// The other note has a block with the same number.
#[gpui::test]
fn it_ends_in_its_own_note_whatever_is_open(cx: &mut TestAppContext) {
    let _g = guard("own-note");
    let (ws, cx) = open(cx);
    let one = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    let two = note(&ws, "SYNC TEST b", cx);
    ws.update(cx, |ws, cx| ws.end_recording(cx));
    cx.run_until_parked();
    flush(&ws, cx);
    recorded(one);
    assert_eq!(saved(two, B), None);
    ws.update_in(cx, |ws, window, cx| ws.open(one, window, cx));
    assert!(has_file(shown(&ws, B, cx)));
}

/// Every undo and redo step has the recording, not one still running.
#[gpui::test]
fn undo_after_a_stop_never_brings_back_recording(cx: &mut TestAppContext) {
    let _g = guard("undo");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    // Written above it while it runs, and one of the two undone.
    for _ in 0..2 {
        edit(&ws, cx, |c| {
            c.checkpoint();
            c.doc.blocks[0].text.insert_plain(0, "x", Default::default());
        });
    }
    edit(&ws, cx, |c| assert!(c.undo()));
    click(stop(B), cx);
    let mut undone = 0;
    while ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| { cx.notify(); ed.core.undo() })) {
        cx.run_until_parked();
        assert!(has_file(shown(&ws, B, cx)), "undo {undone}");
        undone += 1;
    }
    assert_eq!(undone, 1);
    let mut redone = 0;
    while ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| { cx.notify(); ed.core.redo() })) {
        cx.run_until_parked();
        assert!(has_file(shown(&ws, B, cx)), "redo {redone}");
        redone += 1;
    }
    assert_eq!(redone, 2);
    flush(&ws, cx);
    recorded(n);
}

#[gpui::test]
fn its_block_deleted_it_stops_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let _g = guard("block-gone");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    edit(&ws, cx, |c| {
        c.checkpoint();
        c.doc.blocks.remove(1);
    });
    assert_eq!(COUNT.get(), (1, 1), "it stopped");
    let said = notice(&ws, cx);
    assert!(said.contains("deleted") && said.contains("/audio/") && said.ends_with(".m4a"), "{said}");
    assert_eq!(shown(&ws, B, cx), None);
    edit(&ws, cx, |c| assert!(c.undo()));
    assert!(has_file(shown(&ws, B, cx)));
    flush(&ws, cx);
    recorded(n);
}

#[gpui::test]
fn its_note_deleted_it_stops_and_the_file_stays(cx: &mut TestAppContext) {
    let _g = guard("note-gone");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST b", cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, cx| { sh.library.remove(n); cx.notify() }));
    cx.run_until_parked();
    assert_eq!(COUNT.get(), (1, 1), "it stopped");
    assert!(notice(&ws, cx).contains("its note was deleted"));
    assert_eq!(std::fs::read_dir(super::audio_dir()).unwrap().count(), 1);
}

/// The AI's own undo puts the note back with the recording in it.
#[gpui::test]
fn the_ais_undo_has_the_recording_too(cx: &mut TestAppContext) {
    let _g = guard("ai-undo");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    let doc = ws.read_with(cx, |ws, cx| ws.lib(cx).get(n).cloned());
    let mut entry = crate::ai_journal::Entry::note("SYNC TEST");
    entry.notes = vec![crate::ai_journal::Touched { id: n, before: doc.clone(), after: doc, place_before: None, place_after: None }];
    crate::ai_journal::journal().entries.push(entry);
    click(stop(B), cx);
    let j = crate::ai_journal::journal();
    let t = &j.entries[0].notes[0];
    for d in [&t.before, &t.after] {
        assert!(has_file(d.as_ref().unwrap().blocks.iter().find(|b| b.id == B).map(|b| b.kind.clone())));
    }
}

/// Another window closed, or this one with another still open.
#[gpui::test]
fn closing_one_of_two_windows_it_goes_on(cx: &mut TestAppContext) {
    let _g = guard("close-one");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let n = note(&a, "SYNC TEST a", acx);
    start(&a, B, acx);
    let (b, bcx) = open(&mut second);
    b.update_in(bcx, |ws, window, cx| ws.open(n, window, cx));
    drop(a);
    acx.update(|window, _| window.remove_window());
    bcx.run_until_parked();
    assert_eq!(COUNT.get(), (1, 0), "it runs on");
    click(stop(B), bcx);
    flush(&b, bcx);
    recorded(n);
}

/// A note left with a recording running in it, then a crash: `text` is in
/// the file.
pub fn crash(ws: Entity<Workspace>, text: &[u8], cx: &mut VisualTestContext) {
    let path = ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        let r = sh.recording.take().unwrap();
        r.path.clone()
    }));
    std::fs::write(path, text).unwrap();
}

fn kept() -> String {
    crate::persistence::read_meta(super::KEY).unwrap_or_default()
}

#[gpui::test]
fn after_a_crash_the_file_goes_into_its_note(cx: &mut TestAppContext) {
    let _g = guard("crash");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    assert!(kept().starts_with(&format!("{} {} ", n.0, B.0)) && !kept().contains('/'), "{}", kept());
    crash(ws, b"SYNC TEST", cx);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    recorded(n);
    assert_eq!(kept(), "");
}

/// The file can't be played: the block says so, and can be removed. The
/// note itself doesn't say it.
#[gpui::test]
fn a_cut_off_recording_says_so_and_can_be_removed(cx: &mut TestAppContext) {
    let _g = guard("cut-off");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    crash(ws.clone(), b"half", cx);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    assert_eq!(kept(), "");
    assert_eq!(saved(n, B), Some((String::new(), 0.)), "only drawn");
    assert_eq!(super::cut_off(), [B], "known at every later launch");
    // As the app has it from its start.
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.cut_off = super::cut_off()));
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("audio-interrupted-501").is_some());
    click("audio-remove-501", cx);
    assert!(cx.pending_prompt().is_none(), "nothing to ask: it runs nowhere");
    flush(&ws, cx);
    assert_eq!(saved(n, B), None);
}

/// Cut off on this Mac: said, with Remove, at the launch after and at
/// every one after that, until it's removed.
#[gpui::test]
fn one_cut_off_here_has_its_remove_after_restarts(cx: &mut TestAppContext, second: &mut TestAppContext, third: &mut TestAppContext) {
    let _g = guard("cut-off-restart");
    let n = {
        let (ws, cx) = open(cx);
        let n = note(&ws, "SYNC TEST a", cx);
        start(&ws, B, cx);
        crash(ws, b"half", cx);
        n
    };
    for (app, last) in [(second, false), (third, true)] {
        let (ws, cx) = open(app);
        ws.update_in(cx, |ws, window, cx| ws.open(n, window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("audio-interrupted-501").is_some(), "last launch: {last}");
        assert!(cx.debug_bounds("audio-elsewhere-501").is_none());
        if last {
            click("audio-remove-501", cx);
            flush(&ws, cx);
            assert_eq!(saved(n, B), None);
        } else {
            assert!(cx.debug_bounds("audio-remove-501").is_some());
        }
    }
}

/// Its note deleted and brought back, which gives the note another number
/// here: the cut-off recording still has its Remove.
#[gpui::test]
fn one_cut_off_here_has_its_remove_when_its_note_is_restored(cx: &mut TestAppContext, again: &mut TestAppContext) {
    let _g = guard("cut-off-restored");
    crate::persistence::write_meta(crate::trash_ui::SWITCH, "1");
    let n = {
        let (ws, cx) = open(cx);
        let n = note(&ws, "SYNC TEST a", cx);
        start(&ws, B, cx);
        crash(ws, b"half", cx);
        n
    };
    let (ws, cx) = open(again);
    let uid = |id: DocId| -> String { crate::persistence::open().unwrap().query_row("SELECT uid FROM cards WHERE id = ?1", [id.0 as i64], |r| r.get(0)).unwrap() };
    let a = uid(n);
    note(&ws, "SYNC TEST after it", cx);
    ws.update_in(cx, |ws, window, cx| ws.delete_doc(n, window, cx));
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.restore_deleted(&a, window, cx));
    cx.run_until_parked();
    let back = ws.read_with(cx, |ws, _| ws.current).expect("it opens");
    assert_eq!(uid(back), a);
    assert_ne!(back, n, "another number, or this proves nothing");
    assert!(cx.debug_bounds("audio-interrupted-501").is_some() && cx.debug_bounds("audio-remove-501").is_some());
}

/// One this Mac knows nothing of (the phone records it now): said to be
/// another device's. Its Remove would stop it there, so it asks first:
/// only a yes takes the block out, and ⌘Z brings it back.
#[gpui::test]
fn one_running_on_another_device_asks_before_its_remove(cx: &mut TestAppContext) {
    let _g = guard("elsewhere");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.cut_off = vec![BlockId(500)]));
    edit(&ws, cx, |c| {
        c.doc.blocks[1].kind = BlockKind::Audio { src: String::new(), duration_s: 0. };
        c.touch();
    });
    assert!(cx.debug_bounds("audio-elsewhere-501").is_some());
    assert!(cx.debug_bounds("audio-interrupted-501").is_none());
    let as_the_phone_has_it = Some((String::new(), 0.));
    let steps = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.revision());
    let before = steps(cx);
    click("audio-remove-501", cx);
    let (asked, detail) = cx.pending_prompt().expect("it asks");
    assert_eq!(asked, crate::editor::kept::REMOVE_QUESTION);
    assert_eq!(detail, crate::editor::kept::REMOVE_DETAIL);
    assert_eq!(steps(cx), before, "nothing before the answer");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    flush(&ws, cx);
    assert_eq!((steps(cx), saved(n, B)), (before, as_the_phone_has_it.clone()), "a no changes nothing");
    click("audio-remove-501", cx);
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    flush(&ws, cx);
    assert_eq!(saved(n, B), None);
    assert!(cx.debug_bounds("audio-elsewhere-501").is_none());
    edit(&ws, cx, |c| assert!(c.undo()));
    flush(&ws, cx);
    assert_eq!(saved(n, B), as_the_phone_has_it, "the same block back, in one step");
    assert!(super::cut_off().is_empty(), "never taken for one cut off here");
    // Its recording came while the question was open: it stays.
    click("audio-remove-501", cx);
    let done = BlockKind::Audio { src: "a.m4a".into(), duration_s: 3. };
    edit(&ws, cx, |c| {
        c.doc.blocks[1].kind = done.clone();
        c.touch();
    });
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    assert_eq!(shown(&ws, B, cx), Some(done));
}

/// Only a plain name of a file in `audio/` is taken.
#[gpui::test]
fn a_kept_name_stays_inside_the_audio_folder(cx: &mut TestAppContext) {
    let _g = guard("names");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    crash(ws, b"SYNC TEST", cx);
    let dir = crate::persistence::app_dir();
    std::fs::write(dir.join("out.m4a"), b"SYNC TEST").unwrap();
    std::os::unix::fs::symlink(dir.join("out.m4a"), dir.join("audio/link.m4a")).unwrap();
    for file in ["../out.m4a", "link.m4a", "..", "", "/etc/hosts", &dir.join("out.m4a").to_string_lossy()] {
        crate::persistence::write_meta(super::KEY, &format!("{} {} {file}", n.0, B.0));
        super::recover(&mut crate::persistence::open_library().unwrap());
        assert_eq!(saved(n, B), Some((String::new(), 0.)), "{file}");
    }
}

/// What was typed just before the stop, not in the library yet, is kept.
#[gpui::test]
fn an_edit_not_saved_yet_stays(cx: &mut TestAppContext) {
    let _g = guard("unsaved");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            ed.core.checkpoint();
            ed.core.doc.blocks[0].text = RichText::plain("SYNC TEST typed");
        });
        ws.end_recording(cx);
    });
    flush(&ws, cx);
    recorded(n);
    let lib = crate::persistence::open_library().unwrap();
    assert_eq!(lib.get(n).unwrap().blocks[0].text.text, "SYNC TEST typed");
}

/// Stopped while another note is shown: back in its own, ⌘Z and ⇧⌘Z
/// still work, and no step brings back a block that's still recording.
#[gpui::test]
fn undo_after_it_ended_in_a_note_not_shown(cx: &mut TestAppContext) {
    let _g = guard("kept-undo");
    let (ws, cx) = open(cx);
    let other = note(&ws, "SYNC TEST b", cx);
    let n = note(&ws, "SYNC TEST a", cx);
    start(&ws, B, cx);
    edit(&ws, cx, |c| {
        c.checkpoint();
        c.doc.blocks[0].text = RichText::plain("SYNC TEST typed");
    });
    flush(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.end_recording(cx));
    recorded(n);
    ws.update_in(cx, |ws, window, cx| ws.open(n, window, cx));
    cx.run_until_parked();
    edit(&ws, cx, |c| {
        let ended = |c: &learning_skills_core::Core| c.doc.blocks.iter().all(|b| !b.kind.is_recording());
        assert!(c.can_undo() && ended(c));
        while c.undo() {
            assert!(ended(c));
        }
        while c.redo() {
            assert!(ended(c));
        }
        assert_eq!(c.doc.blocks[0].text.text, "SYNC TEST typed");
    });
}

/// The first recording and notes typed at once, with real keys: the words
/// are in a paragraph below, and Backspace back to its start and past it
/// doesn't end the recording.
#[gpui::test]
fn notes_typed_while_it_runs_go_below_it(cx: &mut TestAppContext) {
    let _g = guard("typing");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    start(&ws, B, cx);
    let caret = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel.unwrap().caret.block);
    assert_ne!(caret, B, "the caret is below it already");
    cx.simulate_input("ab");
    cx.run_until_parked();
    let texts = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().map(|b| b.text.text.clone()).collect::<Vec<_>>());
    assert_eq!(texts(cx), ["SYNC TEST", "", "ab"]);
    for _ in 0..5 {
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
    }
    assert_eq!(texts(cx), ["SYNC TEST", "", ""]);
    assert_eq!(COUNT.get(), (1, 0), "it runs on");
    cx.simulate_input("notes");
    click(stop(B), cx);
    flush(&ws, cx);
    recorded(n);
    let after = texts(cx);
    assert_eq!((after.len(), after[0].as_str(), after[2].as_str()), (3, "SYNC TEST", "notes"));
    assert_eq!(after[1], name(n), "its name, nothing typed");
}

/// Everything selected and ⌫, a letter, or the AI's replace: it runs on,
/// and the note stays as it is.
#[gpui::test]
fn a_selection_replaced_never_stops_it(cx: &mut TestAppContext) {
    let _g = guard("selected");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    start(&ws, B, cx);
    let before = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone());
    edit(&ws, cx, |c| {
        let pos = |block| learning_skills_core::Pos { block, offset: 0 };
        let last = c.doc.blocks.last().unwrap().id;
        assert_ne!(last, B, "a paragraph below it");
        c.set_sel(learning_skills_core::Sel { anchor: pos(BlockId(500)), caret: pos(last) });
    });
    cx.simulate_keystrokes("backspace");
    cx.simulate_input("x");
    let said = ws.update_in(cx, |ws, window, cx| ws.run_command("edit.replace_selection", &serde_json::json!({ "markdown": "new" }), crate::app::commands::By::User, window, cx));
    assert!(said.unwrap_err().contains("nothing was changed"));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone()), before);
    assert_eq!(COUNT.get(), (1, 0), "it runs on");
    click(stop(B), cx);
    flush(&ws, cx);
    recorded(n);
}

/// The AI rewrites the note from what it read before the recording
/// started: its words go in and the recording runs on; `undo` takes the
/// words back, not the recording.
fn a_rewrite_undone(name: &str, cx: &mut TestAppContext, undo: impl FnOnce(&Entity<Workspace>, &mut VisualTestContext)) {
    let _g = guard(name);
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    start(&ws, B, cx);
    let blocks = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone());
    let before = blocks(cx);
    let args = serde_json::json!({ "id_or_slug": n.0.to_string(), "markdown": "SYNC TEST, rewritten\n\nmore" });
    ws.update(cx, |ws, cx| ws.apply_tool_call("write_note", &args, crate::mcp::Asked::Yes, cx)).unwrap();
    cx.run_until_parked();
    let after = blocks(cx);
    assert!(after[0].text.text == "SYNC TEST, rewritten" && after.iter().any(|b| b.text.text == "more"), "{after:?}");
    assert_eq!((COUNT.get(), after[1].id, after[1].kind.is_recording()), ((1, 0), B, true), "it runs on in its place");
    undo(&ws, cx);
    cx.run_until_parked();
    assert_eq!((COUNT.get(), blocks(cx)), ((1, 0), before), "one step back, and it runs on");
    click(stop(B), cx);
    flush(&ws, cx);
    recorded(n);
}

#[gpui::test]
fn the_ais_rewrite_never_stops_it(cx: &mut TestAppContext) {
    a_rewrite_undone("ai-rewrite", cx, |_, cx| cx.simulate_keystrokes("cmd-z"));
}

#[gpui::test]
fn the_assistants_undo_of_a_rewrite_never_stops_it(cx: &mut TestAppContext) {
    a_rewrite_undone("ai-rewrite-undo", cx, |ws, cx| {
        let e = crate::ai_journal::journal().entries.last().unwrap().id;
        assert!(ws.update(cx, |ws, cx| ws.undo_ai_entry(e, cx)).is_some());
    });
}

/// The AI reads the note while it runs and writes it after it ended: the
/// recording stays with its sound, and one undo takes only the AI's words
/// back.
#[gpui::test]
fn the_ais_rewrite_keeps_one_that_ended_since(cx: &mut TestAppContext) {
    let _g = guard("ai-ended");
    let (ws, cx) = open(cx);
    let n = note(&ws, "SYNC TEST a", cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    start(&ws, B, cx);
    let call = |tool: &str, args: serde_json::Value, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| ws.apply_tool_call(tool, &args, crate::mcp::Asked::Yes, cx)).unwrap();
        cx.run_until_parked();
    };
    let blocks = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.clone());
    call("read_note", serde_json::json!({ "id_or_slug": n.0.to_string() }), cx);
    click(stop(B), cx);
    flush(&ws, cx);
    let before = blocks(cx);
    let sound = saved(n, B).expect("recorded");
    call("write_note", serde_json::json!({ "id_or_slug": n.0.to_string(), "markdown": "SYNC TEST, rewritten\n\n<!-- audio:  (0.0s) -->\n\nmore" }), cx);
    let texts: Vec<String> = blocks(cx).iter().filter(|b| b.id != B).map(|b| b.text.text.clone()).collect();
    assert_eq!(texts, ["SYNC TEST, rewritten", "more"]);
    assert_eq!(saved(n, B), Some(sound.clone()), "with its sound, on disk");
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!(blocks(cx), before, "one step back");
    flush(&ws, cx);
    assert_eq!(saved(n, B), Some(sound));
}

/// Record Again keeps the old take in the block meanwhile, so the block
/// looks finished: the AI's rewrite keeps it too.
#[gpui::test]
fn the_ais_rewrite_never_stops_a_new_take(cx: &mut TestAppContext) {
    let _g = guard("ai-again");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    for (tool, args) in [
        ("write_note", serde_json::json!({ "id_or_slug": n.0.to_string(), "markdown": "all new" })),
        ("replace_block", serde_json::json!({ "id_or_slug": n.0.to_string(), "block": B.0.to_string(), "markdown": "and more" })),
    ] {
        ws.update(cx, |ws, cx| ws.apply_tool_call(tool, &args, crate::mcp::Asked::Yes, cx)).unwrap();
        cx.run_until_parked();
        assert!(running(&ws, cx), "{tool}: it runs on");
        assert_eq!(shown(&ws, B, cx), Some(BlockKind::Audio { src: old.clone(), duration_s: 12.5 }), "{tool}");
    }
    // Selected with what's under it, by the AI's replace and by a key.
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    edit(&ws, cx, |c| {
        let last = c.doc.blocks.last().unwrap().id;
        assert_ne!(last, B);
        let pos = |block| learning_skills_core::Pos { block, offset: 0 };
        c.set_sel(learning_skills_core::Sel { anchor: pos(B), caret: pos(last) });
    });
    let no = ws.update_in(cx, |ws, window, cx| ws.run_command("edit.replace_selection", &serde_json::json!({ "markdown": "new" }), crate::app::commands::By::Ai, window, cx));
    assert_eq!(no.unwrap_err(), crate::mcp::RECORDING_STAYS);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert!(running(&ws, cx) && shown(&ws, B, cx).is_some(), "it runs on");
}

/// ⌘Z takes back edits made while it runs, and it runs on. One more takes
/// back the recording itself: it stops, its file is kept, a line says
/// where, and ⌘⇧Z brings it back finished.
#[gpui::test]
fn undo_past_its_start_stops_it_and_redo_brings_it_back_finished(cx: &mut TestAppContext) {
    let _g = guard("undo-start");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST a", cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    edit(&ws, cx, |c| c.set_sel(learning_skills_core::Sel::caret(learning_skills_core::Pos { block: BlockId(500), offset: 9 })));
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.record_at_caret(cx)));
    cx.run_until_parked();
    assert_eq!(COUNT.get(), (1, 0), "it runs");
    let clips = |cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().filter(|b| matches!(b.kind, BlockKind::Audio { .. })).map(|b| b.kind.clone()).collect::<Vec<_>>())
    };
    cx.simulate_input("ab");
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!((COUNT.get(), clips(cx).len()), ((1, 0), 1), "the typing undone, it runs on");
    cx.simulate_keystrokes("cmd-z");
    cx.run_until_parked();
    assert_eq!((COUNT.get(), clips(cx).len()), ((1, 1), 0), "it stopped");
    let said = notice(&ws, cx);
    assert!(said.contains("deleted") && said.ends_with(".m4a"), "{said}");
    assert_eq!(std::fs::read_dir(super::audio_dir()).unwrap().count(), 1, "its file");
    cx.simulate_keystrokes("cmd-shift-z");
    cx.run_until_parked();
    let back = clips(cx);
    assert!(back.len() == 1 && has_file(Some(back[0].clone())), "{back:?}");
}

// ---- Record Again (record-again.md) ----

fn act(ws: &Entity<Workspace>, a: crate::editor::render::AudioAction, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.audio_action(&a, cx));
    cx.run_until_parked();
}

fn again(ws: &Entity<Workspace>, b: BlockId, cx: &mut VisualTestContext) {
    act(ws, crate::editor::render::AudioAction::RecordAgain(b), cx);
}

fn running(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, cx| ws.shared.read(cx).recording.is_some())
}

/// A note with block `B` recorded (12.5 s), named "SYNC TEST talk"; its
/// file.
fn a_recording(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, String) {
    let n = note(ws, "SYNC TEST a", cx);
    start(ws, B, cx);
    click(stop(B), cx);
    edit(ws, cx, |c| assert!(c.rename_clip(B, "SYNC TEST talk")));
    flush(ws, cx);
    let (src, _) = saved(n, B).expect("recorded");
    (n, src)
}

/// The same block, its name kept; the new take's file and length. The
/// old file is still there. While it runs the block keeps the old one.
#[gpui::test]
fn record_again_puts_a_new_take_into_the_same_block(cx: &mut TestAppContext) {
    let _g = guard("again");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    assert!(running(&ws, cx), "a new take runs");
    assert_eq!(COUNT.get(), (2, 1));
    assert_eq!(shown(&ws, B, cx), Some(BlockKind::Audio { src: old.clone(), duration_s: 12.5 }), "the old one while it runs");
    // Nothing ends it on its own: its block isn't an empty recording.
    ws.update(cx, |ws, cx| ws.end_recording_if_gone(cx));
    cx.run_until_parked();
    assert!(running(&ws, cx), "still running");
    TAKE_LEN.set(30.);
    act(&ws, crate::editor::render::AudioAction::StopRecording(B), cx);
    flush(&ws, cx);
    let (new, len) = saved(n, B).expect("a recording");
    assert_ne!(new, old);
    assert_eq!(len, 30.);
    assert_eq!(name(n), "SYNC TEST talk", "its name kept");
    assert!(super::clip_file(&old).is_some() && super::clip_file(&new).is_some(), "both files");
    assert_eq!(kept(), "");
}

/// The old take is in the block while a new one is made: ⌫ below it, ⌦
/// above it and either on it leave it, and it runs on.
#[gpui::test]
fn no_key_beside_it_stops_a_new_take(cx: &mut TestAppContext) {
    let _g = guard("again-keys");
    let (ws, cx) = open(cx);
    a_recording(&ws, cx);
    again(&ws, B, cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    let below = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[2].id);
    let mut ended = vec![];
    for (block, offset, key) in [(below, 0, "backspace"), (BlockId(500), 9, "delete"), (B, 0, "backspace"), (B, 0, "delete")] {
        edit(&ws, cx, |c| c.set_sel(learning_skills_core::Sel::caret(learning_skills_core::Pos { block, offset })));
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        if !running(&ws, cx) {
            ended.push((block, key));
            edit(&ws, cx, |c| assert!(c.undo()));
            again(&ws, B, cx);
        }
    }
    assert!(ended.is_empty(), "{ended:?}");
}

/// Vim's keys that delete leave it too, and say so.
#[gpui::test]
fn no_vim_key_stops_a_new_take(cx: &mut TestAppContext) {
    let _g = guard("again-vim");
    let (ws, cx) = open(cx);
    a_recording(&ws, cx);
    again(&ws, B, cx);
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.set_vim(true, false, cx)));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    let mut ended = vec![];
    for (block, keys) in [(BlockId(500), "d j"), (B, "d d"), (B, "c c"), (BlockId(500), "shift-v j d"), (BlockId(500), "v j j d"), (BlockId(500), "d shift-g"), (B, "x"), (BlockId(500), "shift-j")] {
        edit(&ws, cx, |c| c.set_sel(learning_skills_core::Sel::caret(learning_skills_core::Pos { block, offset: 0 })));
        ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| ed.notice = None));
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let quiet = matches!(keys, "x" | "shift-j"); // they take no whole block
        if !running(&ws, cx) || !(quiet || notice(&ws, cx).contains("isn\u{2019}t finished")) {
            ended.push(keys);
            if !running(&ws, cx) {
                cx.simulate_keystrokes("escape u");
                cx.run_until_parked();
                again(&ws, B, cx);
            }
        }
    }
    assert_eq!(ended, Vec::<&str>::new());
}

/// ⌘Z puts the old take back, redo the new one; both files stay.
#[gpui::test]
fn undo_and_redo_swap_the_takes(cx: &mut TestAppContext) {
    let _g = guard("again-undo");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    TAKE_LEN.set(30.);
    act(&ws, crate::editor::render::AudioAction::StopRecording(B), cx);
    let new = saved_now(&ws, cx);
    assert_ne!(new.0, old);
    edit(&ws, cx, |c| assert!(c.undo()));
    assert_eq!(saved_now(&ws, cx), (old.clone(), 12.5), "undo: the old take");
    flush(&ws, cx);
    assert_eq!(saved(n, B), Some((old.clone(), 12.5)));
    edit(&ws, cx, |c| assert!(c.redo()));
    assert_eq!(saved_now(&ws, cx), new, "redo: the new one");
    flush(&ws, cx);
    assert_eq!(saved(n, B), Some(new.clone()));
    assert_eq!(name(n), "SYNC TEST talk");
    assert!(super::clip_file(&old).is_some() && super::clip_file(&new.0).is_some());
}

fn saved_now(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, f32) {
    match shown(ws, B, cx) {
        Some(BlockKind::Audio { src, duration_s }) => (src, duration_s),
        k => panic!("{k:?}"),
    }
}

/// A take that can't start, or ends unplayable: the block as it was, not
/// a paragraph, its name too.
#[gpui::test]
fn a_take_that_fails_leaves_the_recording_as_it_was(cx: &mut TestAppContext) {
    let _g = guard("again-fails");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    ALLOWED.set(false);
    again(&ws, B, cx);
    assert!(!running(&ws, cx));
    assert!(notice(&ws, cx).contains("couldn\u{2019}t start"), "{}", notice(&ws, cx));
    flush(&ws, cx);
    assert_eq!(saved(n, B), Some((old.clone(), 12.5)), "can't start: as it was");
    ALLOWED.set(true);
    again(&ws, B, cx);
    let path = ws.read_with(cx, |ws, cx| ws.shared.read(cx).recording.as_ref().unwrap().path.clone());
    std::fs::write(&path, b"half").unwrap();
    act(&ws, crate::editor::render::AudioAction::StopRecording(B), cx);
    assert_eq!(notice(&ws, cx), "The new take couldn\u{2019}t be played, so the earlier one is kept.", "said, not silent");
    flush(&ws, cx);
    assert_eq!(saved(n, B), Some((old.clone(), 12.5)), "unplayable: as it was");
    assert_eq!(name(n), "SYNC TEST talk");
    assert!(path.is_file(), "its file is kept too");
    assert!(super::clip_file(&old).is_some());
}

/// Record Again while another recording runs: refused, with the line a
/// second start gets; both blocks as they were.
#[gpui::test]
fn record_again_while_another_runs_is_refused(cx: &mut TestAppContext) {
    let _g = guard("again-busy");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    let other = BlockId(502);
    edit(&ws, cx, |c| {
        c.checkpoint();
        c.doc.blocks.push(Block::new(other, BlockKind::Text));
    });
    start(&ws, other, cx);
    assert!(running(&ws, cx));
    again(&ws, B, cx);
    assert!(notice(&ws, cx).starts_with("Already recording in"), "{}", notice(&ws, cx));
    assert_eq!(COUNT.get(), (2, 1), "nothing new started");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.shared.read(cx).recording.as_ref().map(|r| r.block)), Some(other), "the other runs on");
    assert_eq!(saved_now(&ws, cx), (old.clone(), 12.5));
    flush(&ws, cx);
    assert_eq!(saved(n, B), Some((old, 12.5)));
}

/// The note's blocks on disk: (src, length, name) of each recording.
fn takes(note: DocId) -> Vec<(String, f32, String)> {
    let lib = crate::persistence::open_library().unwrap();
    lib.get(note).unwrap().blocks.iter().filter_map(|b| match &b.kind {
        BlockKind::Audio { src, duration_s } => Some((src.clone(), *duration_s, b.text.text.clone())),
        _ => None,
    }).collect()
}

/// A crash during a re-take never replaces: at the next launch the old
/// take is in its block, the new one in a block of its own below it, and a
/// line says so.
#[gpui::test]
fn a_crash_during_a_retake_keeps_both_takes(cx: &mut TestAppContext) {
    let _g = guard("again-crash");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    assert!(kept().starts_with(&format!("{} {} ", n.0, B.0)) && kept().ends_with(" again") && !kept().contains('/'), "{}", kept());
    crash(ws, b"SYNC TEST", cx);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    let t = takes(n);
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!(t[0], (old.clone(), 12.5, "SYNC TEST talk".into()), "the old take, as it was");
    assert!(t[1].0 != old && t[1].1 == 12.5 && t[1].2 == "SYNC TEST talk (new take)", "{:?}", t[1]);
    assert_eq!(kept(), "");
    assert_eq!(super::take_notice().as_deref(), Some(super::INTERRUPTED));
    assert_eq!(super::take_notice(), None, "said once");
}

/// Quitting during a re-take: both takes kept, the new one below, the old
/// one where it was; the line is left for the next launch.
#[gpui::test]
fn quitting_during_a_retake_keeps_both_takes(cx: &mut TestAppContext) {
    let _g = guard("again-quit");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    TAKE_LEN.set(30.);
    cx.cx.app.borrow_mut().shutdown();
    let t = takes(n);
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!(t[0], (old.clone(), 12.5, "SYNC TEST talk".into()), "the old take, as it was");
    assert!(t[1].0 != old && t[1].1 == 30. && t[1].2 == "SYNC TEST talk (new take)", "{:?}", t[1]);
    assert!(super::clip_file(&old).is_some() && super::clip_file(&t[1].0).is_some());
    assert_eq!(kept(), "");
    assert_eq!(super::take_notice().as_deref(), Some(super::INTERRUPTED));
}

/// The last window closed during a re-take, with the note being edited:
/// the new take goes below in the note shown too, so its save keeps it.
#[gpui::test]
fn closing_the_last_window_during_a_retake_keeps_both(cx: &mut TestAppContext) {
    let _g = guard("again-close");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    // Typed and not saved yet.
    edit(&ws, cx, |c| {
        c.checkpoint();
        c.doc.blocks[0].text.insert_plain(0, "x", Default::default());
    });
    drop(ws);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    let t = takes(n);
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!(t[0].0, old);
    assert_eq!(t[1].2, "SYNC TEST talk (new take)");
    let lib = crate::persistence::open_library().unwrap();
    assert!(lib.get(n).unwrap().blocks[0].text.text.starts_with('x'), "the edit saved too");
}

/// A re-take cut off by a crash: the take before stays, its name too; the
/// cut-off file stays where it is.
#[gpui::test]
fn a_crash_during_a_retake_that_cant_play_keeps_the_take_before(cx: &mut TestAppContext) {
    let _g = guard("again-crash-cut");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    again(&ws, B, cx);
    let path = ws.read_with(cx, |ws, cx| ws.shared.read(cx).recording.as_ref().unwrap().path.clone());
    crash(ws, b"half", cx);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    assert_eq!(saved(n, B), Some((old.clone(), 12.5)), "the take before");
    assert_eq!(name(n), "SYNC TEST talk");
    assert_eq!(kept(), "");
    assert!(path.is_file() && super::clip_file(&old).is_some(), "both files stay");
}

/// The crash record: a first take's (as before Record Again) and a
/// re-take's both read; anything else after the file doesn't.
#[test]
fn the_crash_record_reads_both_kinds() {
    let f = "0a1b-2c.m4a";
    assert_eq!(super::parse(&format!("7 501 {f}")), Some((DocId(7), BlockId(501), f, false)));
    assert_eq!(super::parse(&format!("7 501 {f} again")), Some((DocId(7), BlockId(501), f, true)));
    assert_eq!(super::parse(&format!("7 501 {f} more")), None);
    assert_eq!(super::parse("7 501 ../x.m4a again"), None);
    assert_eq!(super::parse(&format!("7 501 {f} again x")), None);
}

/// An AI edit to the note before Record Again: its undo steps have the
/// new take, so undoing the AI's edit doesn't bring the old one back.
#[gpui::test]
fn the_ais_undo_keeps_the_new_take(cx: &mut TestAppContext) {
    let _g = guard("again-ai-undo");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    let doc = ws.read_with(cx, |ws, cx| ws.lib(cx).get(n).cloned());
    let mut entry = crate::ai_journal::Entry::note("SYNC TEST");
    entry.notes = vec![crate::ai_journal::Touched { id: n, before: doc.clone(), after: doc, place_before: None, place_after: None }];
    crate::ai_journal::journal().entries.push(entry);
    again(&ws, B, cx);
    TAKE_LEN.set(30.);
    act(&ws, crate::editor::render::AudioAction::StopRecording(B), cx);
    let j = crate::ai_journal::journal();
    let t = &j.entries[0].notes[0];
    for d in [&t.before, &t.after] {
        match &d.as_ref().unwrap().blocks.iter().find(|b| b.id == B).unwrap().kind {
            BlockKind::Audio { src, duration_s } => assert!(*src != old && *duration_s == 30., "the new take: {src}"),
            k => panic!("{k:?}"),
        }
    }
}

/// The AI's edit before a re-take, then the last window closed: its undo
/// steps have the new take too, below the recording.
#[gpui::test]
fn closing_the_last_window_the_ais_undo_keeps_the_new_take(cx: &mut TestAppContext) {
    let _g = guard("again-close-ai");
    let (ws, cx) = open(cx);
    let (n, old) = a_recording(&ws, cx);
    let doc = ws.read_with(cx, |ws, cx| ws.lib(cx).get(n).cloned());
    let mut entry = crate::ai_journal::Entry::note("SYNC TEST");
    entry.notes = vec![crate::ai_journal::Touched { id: n, before: doc.clone(), after: doc, place_before: None, place_after: None }];
    crate::ai_journal::journal().entries.push(entry);
    again(&ws, B, cx);
    drop(ws);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    let new = takes(n)[1].0.clone();
    let j = crate::ai_journal::journal();
    let t = &j.entries[0].notes[0];
    for d in [&t.before, &t.after] {
        let srcs: Vec<String> = d.as_ref().unwrap().blocks.iter().filter_map(|b| match &b.kind {
            BlockKind::Audio { src, .. } => Some(src.clone()),
            _ => None,
        }).collect();
        assert_eq!(srcs, [old.clone(), new.clone()], "the old take, then the new one");
    }
}

/// Takes the recording block out of the library, without a redraw (so
/// nothing ends the take: as if it went while the app was closing).
fn drop_block_quietly(ws: &Entity<Workspace>, n: DocId, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            sh.library.get_mut(n).unwrap().blocks.retain(|b| b.id != B);
            crate::persistence::save_changes(&mut sh.library);
        });
        ws.editor.update(cx, |ed, _| ed.core.doc.blocks.retain(|b| b.id != B));
    });
}

/// Its recording gone when a quit cuts the re-take off: the take goes at
/// the note's end, named after it, and the line is left.
#[gpui::test]
fn quitting_with_its_recording_gone_puts_the_take_at_the_end(cx: &mut TestAppContext) {
    let _g = guard("again-quit-gone");
    let (ws, cx) = open(cx);
    let (n, _) = a_recording(&ws, cx);
    again(&ws, B, cx);
    drop_block_quietly(&ws, n, cx);
    cx.cx.app.borrow_mut().shutdown();
    let t = takes(n);
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!(t[0].2, "SYNC TEST talk (new take)");
    let lib = crate::persistence::open_library().unwrap();
    assert!(matches!(lib.get(n).unwrap().blocks.last().unwrap().kind, BlockKind::Audio { .. }), "at the end");
    assert_eq!(kept(), "");
    assert_eq!(super::take_notice().as_deref(), Some(super::INTERRUPTED));
}

/// Its recording gone before a crash's recovery: at the note's end too,
/// named after its file (its old name isn't known then).
#[gpui::test]
fn a_crash_with_its_recording_gone_puts_the_take_at_the_end(cx: &mut TestAppContext) {
    let _g = guard("again-crash-gone");
    let (ws, cx) = open(cx);
    let (n, _) = a_recording(&ws, cx);
    again(&ws, B, cx);
    drop_block_quietly(&ws, n, cx);
    crash(ws, b"SYNC TEST", cx);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    let t = takes(n);
    assert_eq!(t.len(), 1, "{t:?}");
    assert!(t[0].2.starts_with("Recording, ") && t[0].2.ends_with(" (new take)"), "{}", t[0].2);
    assert_eq!(kept(), "");
    assert_eq!(super::take_notice().as_deref(), Some(super::INTERRUPTED));
}

/// Its note gone: the take is in no note, its file kept, and the line
/// names it; on the quit and on the crash path.
#[gpui::test]
fn with_its_note_gone_the_take_is_kept_and_named(cx: &mut TestAppContext) {
    for crashed in [false, true] {
        let _g = guard(if crashed { "again-note-gone-crash" } else { "again-note-gone-quit" });
        let mut app = cx.clone();
        let (ws, wcx) = open(&mut app);
        let (n, _) = a_recording(&ws, wcx);
        again(&ws, B, wcx);
        let path = ws.read_with(wcx, |ws, cx| ws.shared.read(cx).recording.as_ref().unwrap().path.clone());
        ws.update(wcx, |ws, cx| {
            ws.shared.update(cx, |sh, _| {
                sh.library.remove(n);
                crate::persistence::save_changes(&mut sh.library);
            })
        });
        if crashed {
            crash(ws, b"SYNC TEST", wcx);
            let mut lib = crate::persistence::open_library().unwrap();
            super::recover(&mut lib);
        } else {
            wcx.cx.app.borrow_mut().shutdown();
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert!(path.is_file(), "its file kept");
        assert_eq!(kept(), "", "crashed: {crashed}");
        assert_eq!(super::take_notice(), Some(format!("A recording was interrupted and its note is gone; the take is kept in audio/ as {name}")), "crashed: {crashed}");
    }
}

/// A second recovery of the same take (it's in the note already, moved
/// into a list item meanwhile): nothing added, the record cleared, no line.
#[gpui::test]
fn a_take_already_there_is_not_added_twice(cx: &mut TestAppContext) {
    let _g = guard("again-twice");
    let (ws, cx) = open(cx);
    let (n, _) = a_recording(&ws, cx);
    again(&ws, B, cx);
    let record = kept();
    crash(ws, b"SYNC TEST", cx);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    assert_eq!(super::take_notice().as_deref(), Some(super::INTERRUPTED));
    // The kept take moved under a list item.
    let mut lib = crate::persistence::open_library().unwrap();
    let d = lib.get_mut(n).unwrap();
    let i = d.blocks.iter().position(|b| b.text.text.ends_with("(new take)")).unwrap();
    let take = d.blocks.remove(i);
    let mut item = Block::new(BlockId(900), BlockKind::Bullet);
    item.text = RichText::plain("SYNC TEST item");
    item.children.push(take);
    d.blocks.push(item);
    crate::persistence::save_changes(&mut lib);
    crate::persistence::write_meta(super::KEY, &record);
    let mut lib = crate::persistence::open_library().unwrap();
    super::recover(&mut lib);
    let lib = crate::persistence::open_library().unwrap();
    let all = |bs: &[Block]| -> usize {
        fn walk(bs: &[Block]) -> usize { bs.iter().map(|b| usize::from(matches!(b.kind, BlockKind::Audio { .. })) + walk(&b.children)).sum() }
        walk(bs)
    };
    assert_eq!(all(&lib.get(n).unwrap().blocks), 2, "not twice");
    assert_eq!(kept(), "", "cleared");
    assert_eq!(super::take_notice(), None);
}

/// A recording in a note starts while the composer's mic is on: that one
/// is off, and what the recording hears isn't typed there too.
#[gpui::test]
fn a_recording_turns_the_composers_mic_off(cx: &mut TestAppContext) {
    let _g = guard("composer");
    let (ws, cx) = open(cx);
    note(&ws, "SYNC TEST a", cx);
    let (_tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.dictate(None, rx, cx));
    start(&ws, B, cx);
    assert!(running(&ws, cx));
    assert!(ws.read_with(cx, |ws, _| ws.dictation.is_none()));
}
