//! The phone's Deleted Notes: its rows, Empty, and what a restore does to
//! the AI's chats. Made-up notes in temporary libraries.

use super::*;
use crate::ai_levels::AiLevelChoice;
use crate::ai_levels_tests::{chat_with_session, session};
use crate::blocks_tests::{engine, pair};
use crate::trash::{Emptied, SeenDelete};

/// A phone that was paired: its deletes can be restored.
fn paired(name: &str) -> Engine {
    let e = engine(name);
    e.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-deleted"))?)).unwrap();
    e
}

fn note(e: &Engine, parent: Option<&String>, title: &str) -> String {
    e.create_note(parent.cloned(), format!("SYNC TEST {title}")).unwrap()
}

fn rows(e: &Engine) -> Vec<(String, u32)> {
    e.deleted_notes().unwrap().into_iter().map(|r| (r.uid, r.notes_under)).collect()
}

fn seen(e: &Engine) -> Vec<SeenDelete> {
    e.deleted_notes().unwrap().into_iter().flat_map(|r| r.seen).collect()
}

#[test]
fn a_note_deleted_with_the_one_above_it_is_counted_there() {
    let e = paired("dn-rows");
    let p = note(&e, None, "p");
    let c = note(&e, Some(&p), "c");
    let g = note(&e, Some(&c), "g");
    let alone = note(&e, None, "alone");
    assert_eq!(rows(&e), []);
    // `g` on its own first: still under `p`'s row once `p` goes too.
    e.delete(g.clone()).unwrap();
    assert_eq!(rows(&e), [(g.clone(), 0)]);
    e.delete(p.clone()).unwrap();
    e.delete(alone.clone()).unwrap();
    assert_eq!(rows(&e), [(alone.clone(), 0), (p.clone(), 2)], "the latest first");
    assert_eq!(seen(&e).len(), 4, "each delete, the counted ones too");

    assert_eq!(e.restore_note(p.clone()).unwrap(), [p, c, g]);
    assert_eq!(rows(&e), [(alone, 0)]);
}

#[test]
fn empty_hides_what_was_shown_and_nothing_when_the_list_changed() {
    let e = paired("dn-empty");
    let (p, late) = (note(&e, None, "p"), note(&e, None, "late"));
    note(&e, Some(&p), "c");
    e.delete(p).unwrap();
    let shown = seen(&e);
    e.delete(late).unwrap();
    assert_eq!(e.empty_deleted_notes(shown).unwrap(), Emptied::Changed);
    assert_eq!(rows(&e).len(), 2);
    assert_eq!(e.empty_deleted_notes(seen(&e)).unwrap(), Emptied::Done);
    assert_eq!(rows(&e), []);
}

/// Pins today's limit, which the phone's words depend on: before pairing
/// there's no change log, so a delete leaves nothing to restore.
#[test]
fn before_pairing_a_delete_is_for_good() {
    let e = engine("dn-unpaired");
    let n = note(&e, None, "n");
    e.delete(n.clone()).unwrap();
    assert!(!e.is_paired().unwrap());
    assert_eq!(rows(&e), []);
    assert!(matches!(e.restore_note(n), Err(EngineError::NotFound)));
}

#[test]
fn a_restore_under_a_note_locked_meanwhile_cuts_the_chats() {
    let e = paired("dn-cut");
    let p = note(&e, None, "p");
    let c = note(&e, Some(&p), "c");
    e.delete(c.clone()).unwrap();
    e.set_ai_level(p, AiLevelChoice::Locked).unwrap();
    // A chat since the lock, so only the restore can cut it.
    let chat = chat_with_session(&e);
    e.restore_note(c.clone()).unwrap();
    assert!(e.agent().read_note(c).is_err(), "locked from above");
    assert_eq!(session(&e, chat), None, "no chat resumes");
}

/// The Mac locked it while it was deleted here: the lock came by sync, to
/// a note that wasn't in the tree, so nothing was cut then.
#[test]
fn a_restore_of_a_note_with_its_own_lock_cuts_the_chats() {
    let e = paired("dn-own-lock");
    let n = note(&e, None, "n");
    e.set_ai_level(n.clone(), AiLevelChoice::Locked).unwrap();
    e.delete(n.clone()).unwrap();
    let chat = chat_with_session(&e);
    e.restore_note(n).unwrap();
    assert_eq!(session(&e, chat), None, "no chat resumes");
}

#[test]
fn a_restore_of_an_open_note_leaves_the_chats() {
    let e = paired("dn-no-cut");
    let open = note(&e, None, "open");
    let chat = chat_with_session(&e);
    e.delete(open.clone()).unwrap();
    e.restore_note(open).unwrap();
    assert_eq!(session(&e, chat).as_deref(), Some("session-1"));
}

/// A phone that never had a chat has no chat tables: a restore still works.
#[test]
fn a_restore_under_a_lock_works_before_any_chat() {
    let e = paired("dn-no-chats");
    let p = note(&e, None, "p");
    let c = note(&e, Some(&p), "c");
    e.delete(c.clone()).unwrap();
    e.set_ai_level(p, AiLevelChoice::Locked).unwrap();
    assert_eq!(e.restore_note(c.clone()).unwrap(), [c]);
}

/// A note with a table, deleted and restored on the phone while the Mac,
/// which knows nothing of it, edits a cell; after the restore the phone
/// edits another. A restore brings the table back as it was, and the two
/// edits are merged into it cell by cell: one table, the same on both,
/// with every word. Whether the delete reached the hub before the restore
/// or not, and whichever syncs first.
#[test]
fn a_table_restored_here_and_edited_elsewhere_keeps_both_edits() {
    use learning_skills_core::Table;
    fn table(blocks: &mut [Block]) -> &mut Table {
        blocks.iter_mut().find_map(|b| if let BlockKind::Table(t) = &mut b.kind { Some(t) } else { None }).expect("a table")
    }
    fn words(blocks: &[Block]) -> Vec<Vec<Vec<String>>> {
        blocks
            .iter()
            .filter_map(|b| if let BlockKind::Table(t) = &b.kind { Some(t) } else { None })
            .map(|t| t.rows.iter().map(|r| r.iter().map(|c| c.text.text.clone()).collect()).collect())
            .collect()
    }
    for (delete_sent, mac_first) in [(false, true), (false, false), (true, true), (true, false)] {
        let case = format!("delete sent: {delete_sent}, Mac first: {mac_first}");
        let (phone, mac, pt, uid) = pair();
        phone.set_markdown(uid.clone(), "above\n\n| Item | Count |\n|---|---|\n| apples | 3 |\n| bread | 1 |\n\nbelow\n".into()).unwrap();
        let to_hub = || drop(phone.sync_via(&pt, true, 800).unwrap());
        to_hub();
        mac.sync();
        let on_mac = || -> (Library, DocId) {
            let id: i64 = mac.conn.query_row("SELECT id FROM cards WHERE uid = ?", [&uid], |r| r.get(0)).unwrap();
            (read_library(&mac.conn).unwrap(), DocId(id as u64))
        };
        let here = || phone.with(|s| Ok(s.lib.get(s.id(&uid)?).unwrap().blocks.clone())).unwrap();
        let before = here();

        phone.delete(uid.clone()).unwrap();
        if delete_sent {
            to_hub();
        }
        let (mut lib, id) = on_mac();
        table(&mut lib.get_mut(id).unwrap().blocks).rows[1][1].text = RichText::plain("5 from the Mac");
        lib.mark_dirty(id);
        save_changes_in(&mac.conn, &mut lib, learning_skills_store::now()).unwrap();
        phone.restore_note(uid.clone()).unwrap();
        assert_eq!(words(&here()), words(&before), "{case}: back as it was");
        phone
            .with(|s| {
                let id = s.id(&uid)?;
                table(&mut s.lib.get_mut(id).unwrap().blocks).rows[2][0].text = RichText::plain("rye bread");
                s.lib.mark_dirty(id);
                s.save()
            })
            .unwrap();

        for _ in 0..3 {
            if mac_first {
                mac.sync();
                to_hub();
            } else {
                to_hub();
                mac.sync();
            }
        }
        let (lib, id) = on_mac();
        let there = &lib.get(id).unwrap().blocks;
        let rows = learning_skills_store::rows_of;
        assert_eq!(rows(&here()), rows(there), "{case}: the same on both");
        assert_eq!(words(there), [[["Item", "Count"], ["apples", "5 from the Mac"], ["rye bread", "1"]]], "{case}");
        let text: Vec<&str> = there.iter().map(|b| b.text.text.as_str()).collect();
        assert_eq!(text, ["above", "", "below"], "{case}: nothing twice");
        assert_eq!(rows(&here()).len(), 3, "{case}");
        assert!(phone.deleted_notes().unwrap().is_empty(), "{case}");
    }
}
