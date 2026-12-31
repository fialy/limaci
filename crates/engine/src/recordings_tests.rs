//! Recording on the phone (`recordings.rs`): the block while it runs, the
//! finished file and its way to the Mac, and what's left by a crash or a
//! delete. Made-up notes in temporary libraries, and a made-up recording.

use super::*;
use crate::blocks_tests::{engine, ids, texts};
use crate::recordings::{RecordingHere, RecordingPlace};
use learning_skills_core::BlockKind;
use learning_skills_store::{assets, log};
use std::path::{Path, PathBuf};

/// A tenth of a second of silence, AAC in an M4A.
const TINY: &[u8] = include_bytes!("../../store/src/testdata/tiny.m4a");

fn note(e: &Engine, md: &str) -> String {
    let uid = e.create_note(None, "SYNC TEST recording".into()).unwrap();
    if !md.is_empty() {
        e.set_markdown(uid.clone(), md.into()).unwrap();
    }
    uid
}

fn kinds(e: &Engine, uid: &str) -> Vec<BlockKind> {
    e.with(|s| Ok(s.lib.get(s.id(uid)?).unwrap().blocks.iter().map(|b| b.kind.clone()).collect())).unwrap()
}

/// The phone wrote its sound, and made the `.m4a` of it.
fn sound(r: &RecordingHere) {
    std::fs::write(&r.capture, b"made-up sound").unwrap();
    std::fs::write(&r.finished, TINY).unwrap();
}

fn src(r: &RecordingHere) -> String {
    Path::new(&r.finished).file_name().unwrap().to_str().unwrap().to_string()
}

fn audio(e: &Engine, r: &RecordingHere) -> PathBuf {
    e.with(|s| Ok(assets::audio_dir(&s.conn).unwrap())).unwrap().join(src(r))
}

#[test]
fn it_goes_in_after_the_caret_or_at_the_end() {
    let e = engine("rec-place");
    let uid = note(&e, "one\n\ntwo\n");
    let at = ids(&e, &uid);
    let a = e.start_recording(uid.clone(), Some(at[0])).unwrap();
    let b = e.start_recording(uid.clone(), None).unwrap();
    assert_eq!(ids(&e, &uid), [at[0], a.block_id, at[1], b.block_id]);
    let c = e.start_recording(uid.clone(), Some(12345)).unwrap();
    assert_eq!(ids(&e, &uid).last(), Some(&c.block_id));
    assert!(kinds(&e, &uid)[1].is_recording(), "empty, as on the Mac");
    // An empty paragraph: before it, so its caret is right below.
    let uid = note(&e, "one\n");
    let line = e.insert_block_after(uid.clone(), Some(ids(&e, &uid)[0]), String::new()).unwrap();
    let c = e.start_recording(uid.clone(), Some(line)).unwrap();
    assert_eq!(ids(&e, &uid)[1..], [c.block_id, line]);
    assert!(matches!(e.start_recording("gone".into(), None), Err(EngineError::NotFound)));
}

#[test]
fn a_finished_one_is_in_its_note_as_the_macs_are_and_waits_to_go() {
    let e = engine("rec-done");
    e.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-rec"))?)).unwrap();
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    // Writing goes on under it meanwhile.
    e.insert_block_after(uid.clone(), Some(r.block_id), "below".into()).unwrap();
    sound(&r);
    assert_eq!(e.recording_place(r.block_id).unwrap(), RecordingPlace::InNote);
    assert_eq!(e.finish_recording(r.block_id, "Recording, 28 Dec 2026, 09:41".into(), 92.4).unwrap(), RecordingPlace::InNote);
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 92.4 });
    assert_eq!(texts(&e, &uid), ["one", "Recording, 28 Dec 2026, 09:41", "below"]);
    assert_eq!(std::fs::read(audio(&e, &r)).unwrap(), TINY);
    // To the Mac: not taken for one that came from it.
    let row = e.with(|s| Ok(assets::get(&s.conn, &src(&r))?)).unwrap().unwrap();
    assert!(row.have && !row.pushed);
    assert_eq!(e.asset_status().unwrap().waiting_to_upload, 1);
    // Shown as one to play, and nothing is left over.
    let shown = e.note(uid).unwrap().blocks[1].kind.clone();
    assert!(matches!(shown, BlockKindView::Recording { file: Some(_), waiting: None, .. }));
    assert!(!Path::new(&r.capture).exists() && !Path::new(&r.finished).exists());
    assert_eq!(e.recordings_here().unwrap(), []);
    assert!(matches!(e.finish_recording(r.block_id, String::new(), 1.), Err(EngineError::NotFound)));
}

/// The app was ended while it recorded: the next launch knows it, and
/// finishing again after it stopped half-way does no harm.
#[test]
fn one_cut_off_is_known_at_the_next_launch() {
    let e = engine("rec-crash");
    let db = e.with(|s| Ok(s.db_path.to_string_lossy().into_owned())).unwrap();
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    sound(&r);
    // As far as the move to `audio/`, no further.
    std::fs::create_dir_all(audio(&e, &r).parent().unwrap()).unwrap();
    std::fs::rename(&r.finished, audio(&e, &r)).unwrap();
    drop(e);
    let e = Engine::open(db, "Phone".into()).unwrap();
    assert_eq!(e.recordings_here().unwrap(), [r.clone()]);
    e.finish_recording(r.block_id, " ".into(), 0.1).unwrap();
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 0.1 });
    assert_eq!(texts(&e, &uid)[1], "Recording", "never without a name");
    assert_eq!(e.recordings_here().unwrap(), []);
}

#[test]
fn a_file_that_is_no_recording_is_refused_and_kept() {
    let e = engine("rec-bad");
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    assert!(e.finish_recording(r.block_id, "x".into(), 1.).is_err(), "no file");
    std::fs::write(&r.capture, b"cut off").unwrap();
    std::fs::write(&r.finished, b"not a recording").unwrap();
    assert!(e.finish_recording(r.block_id, "x".into(), 1.).is_err());
    assert!(e.finish_recording(r.block_id, "x".into(), f32::NAN).is_err());
    assert!(kinds(&e, &uid)[1].is_recording());
    // Interrupted, until Remove; what was captured stays.
    e.recording_interrupted(r.block_id).unwrap();
    assert!(e.recordings_here().unwrap()[0].interrupted);
    e.remove_recording(r.block_id).unwrap();
    assert_eq!(texts(&e, &uid), ["one"]);
    assert_eq!(e.recordings_here().unwrap(), []);
    assert!(Path::new(&r.capture).exists(), "sound is never deleted");
}

#[test]
fn one_that_could_not_start_leaves_nothing() {
    let e = engine("rec-no-start");
    let uid = note(&e, "");
    let r = e.start_recording(uid.clone(), None).unwrap();
    std::fs::write(&r.capture, b"").unwrap();
    e.remove_recording(r.block_id).unwrap();
    assert!(kinds(&e, &uid).iter().all(|k| *k == BlockKind::Text));
    assert!(!Path::new(&r.capture).exists());
}

/// Its block deleted: the file is kept, and the note isn't changed.
#[test]
fn its_block_deleted_keeps_the_file() {
    let e = engine("rec-block-gone");
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    sound(&r);
    e.delete_block(uid.clone(), r.block_id).unwrap();
    assert_eq!(e.recording_place(r.block_id).unwrap(), RecordingPlace::BlockGone);
    assert_eq!(e.finish_recording(r.block_id, "x".into(), 1.).unwrap(), RecordingPlace::BlockGone);
    assert!(audio(&e, &r).is_file());
    assert_eq!(texts(&e, &uid), ["one"]);
    assert_eq!(e.recordings_here().unwrap(), [], "not one to finish");
}

/// Its note deleted while it ran, then restored: the recording is in it.
#[test]
fn its_note_deleted_then_restored_has_the_recording() {
    let e = engine("rec-note-gone");
    e.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-rec"))?)).unwrap();
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    sound(&r);
    e.delete(uid.clone()).unwrap();
    assert_eq!(e.recording_place(r.block_id).unwrap(), RecordingPlace::NoteGone);
    assert_eq!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).unwrap(), RecordingPlace::NoteGone);
    assert!(audio(&e, &r).is_file());
    e.restore_note(uid.clone()).unwrap();
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 3. });
    assert_eq!(texts(&e, &uid)[1], "Recording, x");
}

/// The same, the note restored on another device: the round that brings it
/// back puts the recording in, and the next one takes it there. Also when that round breaks off after storing the
/// batch (its cursor's write refused): the next one says nothing of it.
#[test]
fn its_note_restored_elsewhere_has_the_recording() {
    restored_elsewhere("rec-two", false);
}

#[test]
fn its_note_restored_by_a_sync_that_breaks_off_has_the_recording() {
    restored_elsewhere("rec-cut", true);
}

fn restored_elsewhere(name: &str, breaks_off: bool) {
    use learning_skills_hub::testing::{FakeFiles, FakeTransport, fake_hub};
    let hub = fake_hub("lib-rec-two");
    let files = FakeFiles::default();
    let device = |name: &str| {
        let e = engine(name);
        e.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-rec-two"))?)).unwrap();
        let t = FakeTransport::with_files(hub.clone(), files.clone());
        t.recordings.set(true);
        (e, t)
    };
    let ((e, t), (other, o)) = (device(&format!("{name}-a")), device(&format!("{name}-b")));
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    sound(&r);
    e.sync_via(&t, true, 800).unwrap();
    other.sync_via(&o, true, 800).unwrap();
    e.delete(uid.clone()).unwrap();
    assert_eq!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).unwrap(), RecordingPlace::NoteGone);
    e.sync_via(&t, true, 800).unwrap();
    other.sync_via(&o, true, 800).unwrap();
    other.restore_note(uid.clone()).unwrap();
    other.sync_via(&o, true, 800).unwrap();
    if breaks_off {
        let sql = |q: &str| e.with(|s| Ok(s.conn.execute_batch(q)?)).unwrap();
        sql("CREATE TRIGGER no_cursor BEFORE INSERT ON meta WHEN NEW.key LIKE '%cursor%' BEGIN SELECT RAISE(ABORT, 'full'); END;");
        assert!(e.sync_via(&t, true, 800).is_err());
        sql("DROP TRIGGER no_cursor;");
    } else {
        e.sync_via(&t, true, 800).unwrap();
    }
    let done = BlockKind::Audio { src: src(&r), duration_s: 3. };
    assert_eq!(kinds(&e, &uid)[1], done);
    e.sync_via(&t, true, 800).unwrap();
    other.sync_via(&o, true, 800).unwrap();
    assert_eq!(kinds(&other, &uid)[1], done);
    assert_eq!(std::fs::read(audio(&other, &r)).unwrap(), TINY, "with its sound");
}

/// The Mac's Remove on the block it took for interrupted: an empty line
/// with the same id. The recording is kept and said to be out of its note,
/// never taken to be in it; the block back, it goes in, at the next open.
#[test]
fn its_block_made_an_empty_line_elsewhere_is_gone() {
    let e = engine("rec-removed");
    let db = e.with(|s| Ok(s.db_path.to_string_lossy().into_owned())).unwrap();
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    sound(&r);
    let kind = |e: &Engine, k: BlockKind| {
        e.with(|s| {
            let id = s.id(&uid)?;
            s.lib.get_mut(id).unwrap().blocks[1].kind = k;
            s.lib.mark_dirty(id);
            s.save()
        })
        .unwrap()
    };
    kind(&e, BlockKind::Text);
    assert_eq!(e.recording_place(r.block_id).unwrap(), RecordingPlace::BlockGone);
    assert_eq!(e.finish_recording(r.block_id, "Recording, x".into(), 1.).unwrap(), RecordingPlace::BlockGone);
    assert!(audio(&e, &r).is_file());
    kind(&e, BlockKind::Audio { src: String::new(), duration_s: 0. });
    drop(e);
    let e = Engine::open(db, "Phone".into()).unwrap();
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 1. });
}

/// The note is never left blank (and deleted) with a recording running.
#[test]
fn a_note_with_only_a_running_recording_is_not_blank() {
    let e = engine("rec-blank");
    let uid = e.create_note(None, String::new()).unwrap();
    e.start_recording(uid.clone(), None).unwrap();
    assert!(!e.delete_if_blank(uid).unwrap());
}

/// Nothing from a damaged line of the library becomes a path.
#[test]
fn a_damaged_line_is_left_out() {
    let e = engine("rec-damaged");
    let line = r#"[{"uid":"u","block":"1","file":"../../library","interrupted":false}, 3, {"uid":"u"}]"#;
    e.with(|s| Ok(learning_skills_store::write_meta_in(&s.conn, "recordings.here", line)?)).unwrap();
    assert_eq!(e.recordings_here().unwrap(), []);
}

/// The note's save fails once the sound is in `audio/` (a full disk): the
/// next try saves the note, and never says it's in while only memory has it.
#[test]
fn a_failed_save_is_tried_again_and_is_on_disk() {
    let e = engine("rec-full");
    let db = e.with(|s| Ok(s.db_path.to_string_lossy().into_owned())).unwrap();
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    sound(&r);
    let sql = |q: &str| e.with(|s| Ok(s.conn.execute_batch(q)?)).unwrap();
    sql("CREATE TRIGGER full_i BEFORE INSERT ON blocks BEGIN SELECT RAISE(ABORT, 'full'); END;
         CREATE TRIGGER full_u BEFORE UPDATE ON blocks BEGIN SELECT RAISE(ABORT, 'full'); END;");
    assert!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).is_err());
    assert!(kinds(&e, &uid)[1].is_recording(), "not in memory either");
    assert!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).is_err(), "still full: not said to be in");
    sql("DROP TRIGGER full_i; DROP TRIGGER full_u;");
    assert_eq!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).unwrap(), RecordingPlace::InNote);
    drop(e);
    let e = Engine::open(db, "Phone".into()).unwrap();
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 3. });
    assert_eq!(std::fs::read(audio(&e, &r)).unwrap(), TINY);
}

/// The notes couldn't be read again after a save that failed: nothing is
/// recorded, put in or removed, and no block is said to be gone, until a
/// read works.
#[test]
fn while_the_library_cant_be_read_again_recordings_wait() {
    let e = engine("rec-unread");
    let uid = note(&e, "one\n");
    let r = e.start_recording(uid.clone(), None).unwrap();
    let before = ids(&e, &uid);
    FAIL_REREADS.with(|f| f.set(true));
    // As a save that failed leaves it: memory without the block, the disk
    // with it.
    e.with(|s| {
        let id = s.id(&uid)?;
        blocks::delete_one(&mut s.lib.get_mut(id).unwrap().blocks, r.block_id)?;
        s.stale = true;
        Ok(())
    })
    .unwrap();
    assert!(e.start_recording(uid.clone(), None).is_err());
    assert!(e.recording_place(r.block_id).is_err(), "not said to be deleted");
    assert_eq!(e.recordings_here().unwrap(), [r.clone()], "not forgotten");
    sound(&r);
    assert!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).is_err());
    assert!(e.remove_recording(r.block_id).is_err());
    FAIL_REREADS.with(|f| f.set(false));
    assert_eq!(ids(&e, &uid), before);
    assert_eq!(e.finish_recording(r.block_id, "Recording, x".into(), 3.).unwrap(), RecordingPlace::InNote);
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 3. });
}

/// The app ended after the line was written and before the block was
/// saved: nothing was recorded, and the next launch says nothing. With
/// sound in the file, it's kept.
#[test]
fn one_without_a_block_or_a_sound_is_forgotten() {
    let e = engine("rec-no-block");
    let uid = note(&e, "one\n");
    let without_block = || {
        let r = e.start_recording(uid.clone(), None).unwrap();
        e.with(|s| {
            let id = s.id(&uid)?;
            crate::blocks::delete_one(&mut s.lib.get_mut(id).unwrap().blocks, r.block_id)?;
            s.lib.mark_dirty(id);
            s.save()
        })
        .unwrap();
        r
    };
    without_block();
    assert_eq!(e.recordings_here().unwrap(), []);
    let r = without_block();
    std::fs::write(&r.capture, b"made-up sound").unwrap();
    assert_eq!(e.recordings_here().unwrap(), [r]);
}

/// Select Text, from the paragraph above a running recording to the one
/// below it: its block goes with the text, its sound is kept.
#[test]
fn text_deleted_over_a_running_one_keeps_the_file() {
    let e = engine("rec-range");
    let uid = note(&e, "above it\n\nbelow it\n");
    let at = ids(&e, &uid);
    let r = e.start_recording(uid.clone(), Some(at[0])).unwrap();
    let seen = e.note_for_selecting(uid.clone()).unwrap().seen;
    let (from, to) = (TextPlace { block: at[0], offset: 5 }, TextPlace { block: at[1], offset: 5 });
    assert_eq!(e.delete_range(uid.clone(), from, to, seen).unwrap(), Vec::<u64>::new());
    assert_eq!(texts(&e, &uid), ["above it"]);
    assert_eq!(e.recording_place(r.block_id).unwrap(), RecordingPlace::BlockGone);
    sound(&r);
    assert_eq!(e.finish_recording(r.block_id, "Recording".into(), 1.).unwrap(), RecordingPlace::BlockGone);
    assert!(audio(&e, &r).is_file());
}

/// Stop while such a delete waits for its Undo: the text goes, the
/// recording that ended in it stays in its note.
#[test]
fn text_deleted_over_one_that_ended_since_leaves_the_recording() {
    let e = engine("rec-range-ended");
    let uid = note(&e, "above it\n\nbelow it\n\nlast\n");
    let at = ids(&e, &uid);
    let r = e.start_recording(uid.clone(), Some(at[0])).unwrap();
    let seen = e.note_for_selecting(uid.clone()).unwrap().seen[..3].to_vec();
    let (from, to) = (TextPlace { block: at[0], offset: 5 }, TextPlace { block: at[1], offset: 5 });
    sound(&r);
    e.finish_recording(r.block_id, "Recording".into(), 1.).unwrap();
    // Shown so while Undo waits, and nothing saved.
    let left = e.preview_delete_range(uid.clone(), from, to, seen.clone()).unwrap();
    assert!(left.changed.is_empty());
    assert_eq!(left.blocks.iter().map(|b| b.id).collect::<Vec<_>>(), [at[0], r.block_id, at[2]]);
    assert_eq!(texts(&e, &uid), ["above it", "Recording", "below it", "last"]);
    assert_eq!(e.delete_range(uid.clone(), from, to, seen).unwrap(), Vec::<u64>::new());
    assert_eq!(texts(&e, &uid), ["above it", "Recording", "last"]);
    assert_eq!(kinds(&e, &uid)[1], BlockKind::Audio { src: src(&r), duration_s: 1. });
}

/// Anything else that changed still stops it, and so does a recording the
/// selection ends on: every word stays.
#[test]
fn text_deleted_over_one_that_ended_is_kept_if_more_changed() {
    let e = engine("rec-range-more");
    let uid = note(&e, "above it\n\nbelow it\n");
    let at = ids(&e, &uid);
    let r = e.start_recording(uid.clone(), Some(at[0])).unwrap();
    let seen = e.note_for_selecting(uid.clone()).unwrap().seen;
    let from = TextPlace { block: at[0], offset: 5 };
    sound(&r);
    e.finish_recording(r.block_id, "Recording".into(), 1.).unwrap();
    let on_it = e.delete_range(uid.clone(), from, TextPlace { block: r.block_id, offset: 1 }, seen[..2].to_vec()).unwrap();
    assert_eq!(on_it, [r.block_id]);
    e.set_block_markdown(uid.clone(), at[1], "below it, changed".into(), None).unwrap();
    let kept = e.delete_range(uid.clone(), from, TextPlace { block: at[1], offset: 5 }, seen).unwrap();
    assert!(kept.contains(&at[1]), "{kept:?}");
    assert_eq!(texts(&e, &uid), ["above it", "Recording", "below it, changed"]);
}

/// What the Mac's Remove did to a recording that ran on the phone: its
/// block an empty line, by a sync. The sound so far is kept, out of the
/// note. One that ended before the Remove came is kept in the note.
#[test]
fn removed_on_another_device_while_it_ran_or_just_after() {
    use learning_skills_hub::testing::{FakeFiles, FakeTransport, fake_hub};
    for ended_first in [false, true] {
        let name = format!("rec-removed-there-{ended_first}");
        let hub = fake_hub("lib-rec");
        let files = FakeFiles::default();
        let device = |n: &str| {
            let e = engine(n);
            e.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-rec"))?)).unwrap();
            let t = FakeTransport::with_files(hub.clone(), files.clone());
            t.recordings.set(true);
            (e, t)
        };
        let ((phone, p), (mac, m)) = (device(&format!("{name}-phone")), device(&format!("{name}-mac")));
        let uid = note(&phone, "one\n");
        let r = phone.start_recording(uid.clone(), None).unwrap();
        sound(&r);
        phone.sync_via(&p, true, 800).unwrap();
        mac.sync_via(&m, true, 800).unwrap();
        assert!(kinds(&mac, &uid)[1].is_recording());
        if ended_first {
            assert_eq!(phone.finish_recording(r.block_id, "Recording, x".into(), 3.).unwrap(), RecordingPlace::InNote);
        }
        mac.with(|s| {
            let id = s.id(&uid)?;
            s.lib.get_mut(id).unwrap().blocks[1].kind = BlockKind::Text;
            s.lib.mark_dirty(id);
            s.save()
        })
        .unwrap();
        mac.sync_via(&m, true, 800).unwrap();
        phone.sync_via(&p, true, 800).unwrap();
        let done = BlockKind::Audio { src: src(&r), duration_s: 3. };
        if ended_first {
            assert!(kinds(&phone, &uid).contains(&done), "both kept");
        } else {
            assert_eq!(phone.recording_place(r.block_id).unwrap(), RecordingPlace::BlockGone);
            assert_eq!(phone.finish_recording(r.block_id, "Recording, x".into(), 3.).unwrap(), RecordingPlace::BlockGone);
            assert!(!kinds(&phone, &uid).contains(&done), "out of its note");
        }
        assert_eq!(std::fs::read(audio(&phone, &r)).unwrap(), TINY, "its sound is kept");
    }
}

/// Rows of `depth` and text, as list items.
fn listed(e: &Engine, uid: &str) -> Vec<(u8, String)> {
    e.with(|s| Ok(s.lib.get(s.id(uid)?).unwrap().blocks.iter().map(|b| (b.depth, b.text.text.clone())).collect())).unwrap()
}

/// In a list: what was under the last item stays under what's left of it,
/// never under the recording.
#[test]
fn text_deleted_over_one_that_ended_keeps_the_list_s_rows_together() {
    let e = engine("rec-range-list");
    let uid = note(&e, "- item A\n- item B\n  - under B\n- last\n");
    let at = ids(&e, &uid);
    let r = e.start_recording(uid.clone(), Some(at[0])).unwrap();
    let seen = e.note_for_selecting(uid.clone()).unwrap().seen[..3].to_vec();
    sound(&r);
    e.finish_recording(r.block_id, "Recording".into(), 1.).unwrap();
    let (from, to) = (TextPlace { block: at[0], offset: 5 }, TextPlace { block: at[1], offset: 5 });
    assert_eq!(e.delete_range(uid.clone(), from, to, seen).unwrap(), Vec::<u64>::new());
    let row = |d: u8, t: &str| (d, t.to_string());
    assert_eq!(listed(&e, &uid), [row(0, "item B"), row(1, "under B"), row(0, "Recording"), row(0, "last")]);
}

/// Moved out of the range since, by another device: a change, so nothing
/// goes and it isn't put back.
#[test]
fn text_deleted_over_one_that_ended_and_moved_is_kept() {
    let e = engine("rec-range-moved");
    let uid = note(&e, "above it\n\nbelow it\n\nlast\n");
    let at = ids(&e, &uid);
    let r = e.start_recording(uid.clone(), Some(at[0])).unwrap();
    let seen = e.note_for_selecting(uid.clone()).unwrap().seen[..3].to_vec();
    sound(&r);
    e.finish_recording(r.block_id, "Recording".into(), 1.).unwrap();
    e.with(|s| {
        let id = s.id(&uid)?;
        let blocks = &mut s.lib.get_mut(id).unwrap().blocks;
        let b = blocks.remove(1);
        blocks.push(b);
        s.lib.mark_dirty(id);
        s.save()
    })
    .unwrap();
    let (from, to) = (TextPlace { block: at[0], offset: 5 }, TextPlace { block: at[1], offset: 5 });
    assert_eq!(e.delete_range(uid.clone(), from, to, seen).unwrap(), [r.block_id]);
    assert_eq!(texts(&e, &uid), ["above it", "below it", "last", "Recording"]);
}
