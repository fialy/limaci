//! "Everything is on your Mac" (`left_here.rs`): each thing that can stay
//! behind is counted until the hub has it, and what can't be read is an
//! error. Made-up notes in temporary libraries.

use crate::blocks_tests::pair;
use crate::left_here::LeftHere;
use learning_skills_store::{log, read_meta_in, write_meta_in};
use learning_skills_sync::{Change, PullResult, PushResult, Transport, TransportError};

/// A tenth of a second of silence, AAC in an M4A.
const TINY: &[u8] = include_bytes!("../../store/src/testdata/tiny.m4a");

const NOTHING: LeftHere =
    LeftHere { known: true, changes: 0, chat_changes: 0, chats_here: 0, recordings_not_in_notes: 0, recordings_without_note: 0, recordings: 0, pictures: 0, files: 0 };

#[test]
fn each_thing_counts_until_the_hub_has_it() {
    let (phone, _mac, pt, uid) = pair();
    for _ in 0..2 {
        phone.sync_via(&pt, true, 800).unwrap();
    }
    assert_eq!(phone.left_here().unwrap(), NOTHING);

    phone.create_note(None, "SYNC TEST waits".into()).unwrap();
    assert!(phone.left_here().unwrap().changes >= 1);

    // Running: not in its note. Finished: its note's change and its sound.
    let r = phone.start_recording(uid, None).unwrap();
    std::fs::write(&r.capture, b"made-up sound").unwrap();
    assert_eq!(phone.left_here().unwrap().recordings_not_in_notes, 1);
    std::fs::write(&r.finished, TINY).unwrap();
    phone.finish_recording(r.block_id, "Lecture".into(), 0.1).unwrap();
    let l = phone.left_here().unwrap();
    assert_eq!((l.recordings_not_in_notes, l.recordings), (0, 1));

    // A picture and a file waiting to go.
    phone
        .with(|s| {
            s.conn.execute_batch(
                "INSERT INTO assets(name, sha256, size, mime, created_at, have, pushed) VALUES
                   ('left.png', 'x', 1, 'image/png', 1, 1, 0), ('files/left.pdf', 'y', 1, 'application/pdf', 1, 1, 0),
                   ('here.png', 'z', 1, 'image/png', 1, 1, 1), ('not-here.png', NULL, NULL, 'image/png', 1, 0, 0);",
            )?;
            Ok(())
        })
        .unwrap();
    let l = phone.left_here().unwrap();
    assert_eq!((l.pictures, l.files, l.recordings), (1, 1, 1), "not what the hub has, nor what isn't here");
}

/// A Mac that can't be reached.
struct Away;

impl Transport for Away {
    fn push(&self, _: &[Change]) -> Result<PushResult, TransportError> {
        Err(TransportError::Offline)
    }
    fn pull(&self, _: Option<u64>, _: usize) -> Result<PullResult, TransportError> {
        Err(TransportError::Offline)
    }
}

/// The changes wait while the Mac can't be reached, and go with a round
/// that works.
#[test]
fn a_change_goes_from_the_count_only_with_a_round_that_worked() {
    let (phone, _mac, pt, _) = pair();
    phone.create_note(None, "SYNC TEST waits".into()).unwrap();
    let waits = phone.left_here().unwrap().changes;
    assert!(waits >= 1);
    assert!(phone.sync_via(&Away, true, 800).is_err());
    assert_eq!(phone.left_here().unwrap().changes, waits);
    for _ in 0..2 {
        phone.sync_via(&pt, true, 800).unwrap();
    }
    assert_eq!(phone.left_here().unwrap(), NOTHING);
}

/// Not paired, or sending the notes again to a Mac that lost some: zeros
/// say nothing.
#[test]
fn it_says_when_it_cant_tell() {
    let alone = crate::blocks_tests::engine("left-alone");
    alone.create_note(None, "SYNC TEST alone".into()).unwrap();
    assert!(!alone.left_here().unwrap().known);

    let (phone, ..) = pair();
    assert!(phone.left_here().unwrap().known);
    phone.with(|s| Ok(write_meta_in(&s.conn, log::META_RESTATING, "1")?)).unwrap();
    assert!(!phone.left_here().unwrap().known);
}

/// The list of recordings can't be read: an error, not "none".
#[test]
fn a_damaged_list_of_recordings_is_an_error() {
    let (phone, _mac, _, uid) = pair();
    let r = phone.start_recording(uid, None).unwrap();
    std::fs::write(&r.capture, b"made-up sound").unwrap();
    let list = phone.with(|s| Ok(read_meta_in(&s.conn, "recordings.here"))).unwrap().unwrap();
    for bad in ["not a list", &list.replace("\"uid\"", "\"uit\"")] {
        phone.with(|s| Ok(write_meta_in(&s.conn, "recordings.here", bad)?)).unwrap();
        assert!(phone.left_here().is_err(), "{bad}");
    }
}

/// Chats: a sent line waits as a change; one held from before chats synced
/// never goes, and is counted.
#[test]
fn chats_count_too() {
    let (phone, ..) = pair();
    phone.send_line(None, "SYNC TEST question".into()).unwrap();
    let l = phone.left_here().unwrap();
    assert!(l.chat_changes >= 1);
    assert_eq!(l.chats_here, 0);
    phone.with(|s| Ok(s.conn.execute("UPDATE chat_lines SET sent = 2", [])?)).unwrap();
    assert_eq!(phone.left_here().unwrap().chats_here, 1);
}

/// Ended, its sound kept, but its note couldn't be saved (a full disk):
/// the block is still empty, so it counts, though its sound may go.
#[test]
fn an_ended_recording_that_isnt_in_its_note_counts() {
    let (phone, _mac, _, uid) = pair();
    let r = phone.start_recording(uid, None).unwrap();
    phone
        .with(|s| {
            let list = read_meta_in(&s.conn, "recordings.here").unwrap();
            let mut v: serde_json::Value = serde_json::from_str(&list).unwrap();
            v[0]["name"] = "Lecture".into();
            v[0]["seconds"] = 1.0.into();
            Ok(write_meta_in(&s.conn, "recordings.here", &v.to_string())?)
        })
        .unwrap();
    assert_eq!(phone.left_here().unwrap().recordings_not_in_notes, 1, "{}", r.block_id);
}

/// Its note deleted: said apart while there's sound, and not at all when
/// nothing was recorded.
#[test]
fn a_recording_whose_note_is_gone_counts_only_with_sound() {
    let (phone, _mac, _, uid) = pair();
    let r = phone.start_recording(uid.clone(), None).unwrap();
    phone.delete(uid).unwrap();
    let out = || {
        let l = phone.left_here().unwrap();
        (l.recordings_not_in_notes, l.recordings_without_note)
    };
    assert_eq!(out(), (0, 0));
    std::fs::write(&r.capture, b"made-up sound").unwrap();
    assert_eq!(out(), (0, 1));
}

/// A picture that came from the Mac and was refused here is said with its
/// note, also once the app was closed and opened; it isn't something left
/// here.
#[test]
fn a_picture_refused_here_is_said_and_isnt_left_here() {
    let (phone, mac, pt, uid) = pair();
    for _ in 0..2 {
        phone.sync_via(&pt, true, 800).unwrap();
    }
    mac.with_picture(&uid, "grows.svg");
    mac.sync();
    phone.sync_via(&pt, false, 800).unwrap();
    phone
        .with(|s| {
            learning_skills_store::assets::note_refusal(&s.conn, "grows.svg", "x")?;
            Ok(())
        })
        .unwrap();
    let said = phone.picture_failures().unwrap();
    assert_eq!(said.iter().map(|f| (f.name.as_str(), f.reason.as_str(), f.note_uid.as_deref())).collect::<Vec<_>>(), [("grows.svg", "This file isn't a picture.", Some(uid.as_str()))]);
    assert_eq!(phone.left_here().unwrap().pictures, 0);
    // Out of its note: nothing more to say.
    phone.set_markdown(uid, "p1\n".into()).unwrap();
    assert!(phone.picture_failures().unwrap().is_empty());
}
