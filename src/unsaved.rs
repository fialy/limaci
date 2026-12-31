//! Words a save refused, and a sync round. A round starts only with
//! everything saved. If a save fails while it's under way, the stored
//! notes may have moved on: the library is read again as after any round,
//! and what's waiting here is put into it, merged with what came in. So
//! the library in memory isn't behind the stored one once a round is over,
//! and a later save can't put old text, places or deletes over newer ones.

use crate::ai_lock::List;
use crate::app::Workspace;
use crate::persistence;
use crate::phone::{OpenNote, keep_as_new_note, open_note_after_round, renamed_both};
use gpui::Context;
use learning_skills_core::{BlockId, DocId, Document, Library};
use learning_skills_store::{ai_marks::AiLevel, log};
use rusqlite::Connection;
use std::collections::HashMap;

/// Said when a move, a new order or a delete was waiting.
const PLACES_UNDONE: &str = "A move or delete here couldn\u{2019}t be saved before a sync, so it was undone.";

/// Notes made here while a round is under way get ids this far above the
/// stored ones, so what the round brings doesn't take the same.
pub(crate) const ID_GAP: u64 = 1_000;

/// What a sync round began with.
#[derive(Default)]
pub struct RoundStart {
    /// The library as stored then: a read transaction left open.
    before: Option<Connection>,
    /// The pull's cursor then: it moves only after what's applied.
    cursor: Option<String>,
}

impl RoundStart {
    pub(crate) fn now() -> Result<Self, String> {
        let conn = persistence::open().map_err(|e| e.to_string())?;
        // Only with a write-ahead log can the round write beside it.
        let wal = conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).is_ok_and(|m| m.eq_ignore_ascii_case("wal"));
        let before = if wal {
            conn.execute_batch("BEGIN; SELECT count(*) FROM meta;").map_err(|e| e.to_string())?;
            Some(conn)
        } else {
            None
        };
        persistence::keep_saved(true);
        Ok(RoundStart { before, cursor: persistence::read_meta(log::META_CURSOR) })
    }

    /// The cursor moved, or a change was applied and the cursor's own
    /// write, after it, failed: the next round finds that change applied
    /// already, and says nothing of it.
    pub(crate) fn applied_something(&self) -> bool {
        let Some(before) = &self.before else { return false };
        if persistence::read_meta(log::META_CURSOR) != self.cursor {
            return true;
        }
        let Ok(now) = persistence::open() else { return false };
        // One that can't be read: read the notes again, to be safe.
        !matches!((last_applied(before), last_applied(&now)), (Ok(a), Ok(b)) if a == b)
    }
}

/// The last change applied, as `conn` sees it. Each is written down in the
/// batch's own transaction, and none is ever taken out.
fn last_applied(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT max(rowid) FROM applied_changes", [], |r| r.get(0))
}

impl Drop for RoundStart {
    /// The round is over (or the next begins, which starts this again).
    fn drop(&mut self) {
        if self.before.is_some() {
            persistence::keep_saved(false);
        }
    }
}

/// What `carry` did.
#[derive(Default)]
struct Carried {
    /// To say: the words, and the note and block they open.
    said: Vec<(String, Option<(DocId, BlockId)>)>,
    /// Notes that have another id now: old to new.
    made: HashMap<DocId, DocId>,
    /// New notes no longer under the note their AI lock came from, as it's
    /// gone: (new, that note and those above it, nearest first).
    of: Vec<(DocId, Vec<DocId>)>,
    any: bool,
}

/// What waits in `old` put into `disk`, the stored library now. `last` is
/// a note as last stored from here: before the round, or by a save since.
/// Words are only added: a note changed on both sides is merged, one
/// deleted there is kept as a new note, and one never stored goes in as it
/// is (with an id of its own if `disk` uses its id). A move or a delete
/// waiting here isn't carried (it's said): the stored tree stands. Notes
/// are matched by slug: a round can give a deleted note's id to a new one.
fn carry(old: &Library, last: &dyn Fn(DocId) -> Option<Document>, disk: &mut Library, from: &[(DocId, String)]) -> Carried {
    let mut out = Carried::default();
    let same = |a: &Document, b: &Document| a.title == b.title && a.blocks == b.blocks;
    let stored = |id: DocId| old.saved_card(id).is_some();
    let states = old.card_states();
    // The stored notes still there, by what they're called now.
    let there: HashMap<DocId, DocId> = states.iter().filter(|(id, _)| stored(*id)).filter_map(|(id, c)| Some((*id, disk.id_for_slug(&c.slug)?))).collect();
    out.made.extend(there.iter().filter(|(a, b)| a != b).map(|(a, b)| (*a, *b)));
    // Ids given out here are above every id either library uses, but for
    // the unsaved notes' own.
    let top = states.iter().map(|(d, _)| d.0).max().unwrap_or(0);
    let mut free: Vec<DocId> = vec![];
    for (id, _) in &states {
        if !stored(*id) && !disk.contains(*id) {
            free.push(*id);
        }
    }
    disk.reserve_ids_through(top);
    for (id, now) in &states {
        let id = *id;
        let Some(ours) = old.get(id) else { continue };
        let first = ours.blocks.first().map_or(BlockId(0), |b| b.id);
        let is = there.get(&id).copied();
        let device = from.iter().find(|(d, _)| Some(*d) == is).map_or("another device", |(_, n)| n.as_str());
        // A copy's place: under the nearest note above that's still there.
        let above = |out: &Carried, disk: &Library| {
            let mut p = old.parent(id);
            while let Some(d) = p {
                if let Some(&n) = out.made.get(&d) {
                    return Some(n);
                }
                if there.contains_key(&d) || (free.contains(&d) && disk.contains(d)) {
                    return Some(d);
                }
                p = old.parent(d);
            }
            None
        };
        // It and the notes above it that are stored: where its AI lock
        // came from.
        let mut line = vec![];
        let mut p = Some(id);
        while let Some(d) = p {
            if stored(d) {
                line.push(d);
            }
            p = old.parent(d);
        }
        if stored(id) {
            let was = last(id);
            if !old.is_dirty(id) || was.as_ref().is_some_and(|w| same(w, &tidied(ours))) {
                continue;
            }
            out.any = true;
            if let Some((id, theirs)) = is.and_then(|d| Some((d, disk.get(d)?.clone()))) {
                let Some(was) = was else {
                    // What it was can't be read: both are kept, ours under
                    // it. Held too: it's not stored yet.
                    if !same(&theirs, ours) && let Some(new) = keep_as_new_note(disk, Some(id), ours) {
                        out.of.push((new, line));
                        out.said.push((
                            format!("\u{201C}{}\u{201D} was also changed on {device}; your unsaved changes were kept as a new note under it.", shown_title(ours)),
                            Some((new, first)),
                        ));
                    }
                    continue;
                };
                // As it reads back: a space at an end isn't an edit.
                let mine = if same(&was, &theirs) { ours.clone() } else { tidied(ours) };
                match open_note_after_round(Some(&was), &mine, true, Some(&theirs), device) {
                    OpenNote::Merged(doc, twins) => {
                        let mut words = vec![];
                        if !twins.is_empty() {
                            words.push(format!("{}: a paragraph was also edited on {device}; both versions are in the note", shown_title(&doc)));
                        }
                        let (a, b, t) = (&ours.title.text, &was.title.text, &theirs.title.text);
                        if a != b && t != b && a != t {
                            words.push(renamed_both(a, t, device));
                        }
                        if !words.is_empty() {
                            out.said.push((words.join(". "), Some((id, twins.first().copied().unwrap_or(first)))));
                        }
                        disk.set_doc(id, doc);
                    }
                    _ => _ = disk.set_doc(id, ours.clone()),
                }
                continue;
            }
            let parent = above(&out, disk);
            let Some(new) = keep_as_new_note(disk, parent, ours) else { continue };
            out.made.insert(id, new);
            out.said.push((
                format!("\u{201C}{}\u{201D} was deleted on another device; your unsaved changes were kept as a new note.", shown_title(ours)),
                Some((new, first)),
            ));
        } else {
            let parent = above(&out, disk);
            // Its own slug, so the links to it stay.
            let new = if disk.contains(id) { disk.add_with_slug("", parent, now.slug.clone()) } else { disk.insert_with_id(id, "", parent, now.slug.clone()) };
            let Some(new) = new.or_else(|| keep_as_new_note(disk, parent, ours)) else { continue };
            disk.set_doc(new, ours.clone());
            out.any = true;
            if new != id {
                out.made.insert(id, new);
            }
        }
        // The nearest one still there: the new one is under it.
        if line.first().is_some_and(|l| !there.contains_key(l)) {
            out.of.push((out.made.get(&id).copied().unwrap_or(id), line));
        }
    }
    let moved = states.iter().any(|(id, now)| old.saved_card(*id).is_some_and(|was| (was.parent, was.position) != (now.parent, now.position)));
    if moved || old.removed().iter().any(|&d| stored(d)) {
        out.said.push((PLACES_UNDONE.into(), None));
    }
    out
}

/// `d` as it reads back once stored.
fn tidied(d: &Document) -> Document {
    let mut d = d.clone();
    learning_skills_core::format::markdown::tidy(&mut d.blocks);
    d
}

fn shown_title(d: &Document) -> &str {
    let t = d.title.text.trim();
    if t.is_empty() { "Untitled" } else { t }
}

impl Workspace {
    /// `disk`, the stored library after a round, with what waits here to
    /// be saved put into it (`carry`) and saved if it can be. True if
    /// anything was: it wants another round.
    pub(crate) fn carry_unsaved(&mut self, mut disk: Library, from: &[(DocId, String)], cx: &mut Context<Self>) -> (Library, bool) {
        if self.lib(cx).is_clean() {
            return (disk, false);
        }
        self.save_current(cx);
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.save_current(cx));
        self.take_given_titles(cx);
        let done = self.shared.update(cx, |s, _| {
            let before = s.round_start.before.as_ref();
            let base = before.and_then(|c| learning_skills_store::read_library(c).ok());
            let mine = persistence::saved_since();
            let last = |id: DocId| mine.get(&id).map(tidied).or_else(|| base.as_ref()?.get(id).cloned());
            let done = carry(&s.library, &last, &mut disk, from);
            for id in s.library.dirty_ids() {
                if let (Some(t), Some(now)) = (s.library.automatic_title(id), s.library.slug(id).and_then(|g| disk.id_for_slug(g))) {
                    disk.set_automatic_title(now, t);
                }
            }
            // A locked note's words stay locked, before anything can read
            // them; a lock that can't be read counts as one.
            for (new, line) in &done.of {
                let mut held = false;
                persistence::with_conn(|now| {
                    let level = before.map_or(AiLevel::Locked, |b| crate::ai_lock::level_it_had(b, now, line[0], &line[1..]));
                    match level {
                        AiLevel::None => {}
                        AiLevel::HandsOff => crate::ai_lock::hold_in(now, List::HandsOff, &[*new]),
                        AiLevel::Locked => crate::ai_lock::hold_in(now, List::Locked, &[*new]),
                    }
                    held = true;
                });
                if let (false, Some(b)) = (held, before) {
                    crate::ai_lock::hold_in(b, List::Locked, &[*new]);
                }
            }
            for (old, new) in &done.made {
                if s.made_here.remove(old) {
                    s.made_here.insert(*new);
                }
                s.pinned.iter_mut().filter(|d| *d == old).for_each(|d| *d = *new);
            }
            if let Some(r) = s.recording.as_mut() {
                r.follow_note(&done.made);
            }
            persistence::save_changes(&mut disk);
            done
        });
        if !done.made.is_empty() {
            self.persist_pinned(cx);
        }
        self.follow_notes(&done.made);
        crate::shared::for_other_windows(cx, me, |ws, _, _| ws.follow_notes(&done.made));
        for (msg, open) in done.said {
            self.editor.update(cx, |ed, cx| ed.queue_loss(msg, open, vec![], cx));
        }
        (disk, done.any)
    }

    /// A quit from the Dock, logging out or shutting down comes without
    /// ⌘Q's question: what a save refused is tried once more, unless he
    /// chose to quit without it. A round under way may have changed the
    /// stored notes: then it's put into those.
    pub(crate) fn save_once_more(&mut self, cx: &mut Context<Self>) {
        if self.lib(cx).is_clean() || self.sh(cx).quit_without {
            return;
        }
        if self.sh(cx).round_start.applied_something() {
            if let Some(disk) = persistence::load() {
                let (lib, _) = self.carry_unsaved(disk, &[], cx);
                self.shared.update(cx, |s, _| s.library = lib);
            }
            return;
        }
        self.take_given_titles(cx);
        self.shared.update(cx, |s, _| persistence::save_changes(&mut s.library));
    }
}
