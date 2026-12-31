//! The AI's actions, each one step that can be undone
//! (`docs/design/ai-control.md` §2): for every note a tool call touched,
//! the note before and after. Undo writes "before" back as a normal local
//! edit (it syncs like any edit); if the note changed since, it's a
//! three-way merge (base: the AI's after, ours: now, theirs: before), so
//! what you or another device wrote since is never dropped.
//!
//! The last 200 actions, app-wide (one AI chat for the app). What a turn
//! did (`step_pill`) and the changes from other apps (`ai_activity`) take
//! their Undo from it, so what's shown and undo can't disagree: each entry
//! says what the AI did in plain words, when, and whether it's undone. Refusals and questions
//! you kept are entries too, with nothing to undo.

use learning_skills_core::{BlockId, DocId, Document, Library};
use std::collections::HashSet;

/// One note in an action: before (`None`: the AI made it) and after,
/// and where it was in the tree (its parent and its index there).
#[derive(Clone, Debug)]
pub struct Touched {
    pub id: DocId,
    pub before: Option<Document>,
    pub after: Option<Document>,
    pub place_before: Option<Place>,
    pub place_after: Option<Place>,
}

/// One note as an Undo changed it, for Redo: `note.before` is the note just
/// before that Undo, `note.after` just after it (`None`: the Undo removed
/// it, and Redo takes it back out of Deleted Notes).
#[derive(Clone, Debug)]
pub struct Redo {
    /// The note's own name in every app; `note.id` is this Mac's, and may
    /// be another once it's back.
    pub uid: String,
    pub note: Touched,
    /// The uids of the notes it's under in `note.place_before` and
    /// `note.place_after`: their ids too may be others by then.
    pub under: [Option<String>; 2],
    /// For one the Undo removed: that delete's own clock, read once it's
    /// saved. Deleted again since, by the person, it isn't Redo's to bring
    /// back.
    pub gone: Option<String>,
}

impl Redo {
    /// The Undo put it back in its place, or took it away.
    fn moved(&self) -> bool {
        self.note.after.is_none() || self.note.place_before != self.note.place_after
    }

    /// Whether it can be made again now: the note and the one it goes
    /// under are here, or the note can come out of Deleted Notes.
    fn can(&self, conn: &rusqlite::Connection) -> bool {
        let there = self.note.after.is_some() && crate::trash_ui::is_here(conn, &self.uid);
        let above = !self.moved() || self.under[0].as_ref().is_none_or(|u| crate::trash_ui::is_here(conn, u));
        above && (there || self.note.after.is_none() && crate::trash_ui::can_come_back(conn, &self.uid, self.gone.as_deref()))
    }

    /// The note with the ids it and the notes it's under have now (`ids`,
    /// by uid). `None`: it isn't here.
    fn now(&self, ids: &std::collections::HashMap<String, DocId>) -> Option<Touched> {
        let place = |p: Option<Place>, i: usize| p.map(|(parent, at)| (parent.map(|old| self.under[i].as_ref().and_then(|u| ids.get(u)).copied().unwrap_or(old)), at));
        Some(Touched { id: *ids.get(&self.uid)?, place_before: place(self.note.place_before, 0), place_after: place(self.note.place_after, 1), ..self.note.clone() })
    }
}

/// A note's parent (none: at the top) and its index among its siblings.
pub type Place = (Option<DocId>, usize);

/// Where `id` is now; `None` when it isn't there.
pub fn place_of(lib: &Library, id: DocId) -> Option<Place> {
    if !lib.contains(id) {
        return None;
    }
    let p = lib.parent(id);
    let sibs = match p {
        Some(p) => lib.children(p),
        None => lib.roots(),
    };
    Some((p, sibs.iter().position(|&c| c == id)?))
}

#[derive(Clone, Debug)]
pub struct Entry {
    /// Stays the same while the entry is kept (the list's buttons name it).
    pub id: u64,
    /// What the AI did, in plain words and past tense.
    pub what: String,
    /// When (Unix seconds).
    pub at: i64,
    /// What it changed; none for a refusal or a question you kept.
    pub notes: Vec<Touched>,
    /// Undone from the list or the panel (`is_undone` also sees ⌘Z).
    pub undone: bool,
    /// What that undo couldn't simply put back, said on its line
    /// (`undo_line`): nothing is merged or left silently.
    pub outcome: Option<String>,
    /// Undone here: what that Undo changed, in its order. Empty: no Redo.
    pub redo: Vec<Redo>,
    /// The chat turn it was made in (`begin_turn`), if one was running:
    /// "Undo this turn" undoes them together.
    pub turn: Option<u64>,
}

static NEXT_TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A new chat turn's id: its calls carry it (`mcp_bridge::Call::turn`),
/// so the entries they make do, and nothing else's does.
pub fn new_turn() -> u64 {
    let turn = NEXT_TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Tests set the counter back (`as_at_launch`); the app never gives a
    // number twice in one run.
    #[cfg(test)]
    crate::mcp_bridge::forget_stopped(turn);
    turn
}

thread_local! {
    /// The turn whose call is being applied on this thread (`Applying`).
    static APPLYING: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    /// The turn this thread makes calls for: a backend's own thread.
    static CALLER: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// While it's held, entries made on this thread carry `turn` (the call
/// being applied); the one before comes back when it's dropped.
pub struct Applying(Option<u64>);

impl Applying {
    pub fn new(turn: Option<u64>) -> Applying {
        Applying(APPLYING.with(|a| a.replace(turn)))
    }
}

impl Drop for Applying {
    fn drop(&mut self) {
        APPLYING.with(|a| a.set(self.0));
    }
}

/// The turn of the call being applied on this thread, if any.
pub fn applying_turn() -> Option<u64> {
    APPLYING.with(|a| a.get())
}

/// This thread makes its calls for turn `turn` (a backend's own thread).
pub fn set_caller_turn(turn: Option<u64>) {
    CALLER.with(|c| c.set(turn));
}

/// The turn this thread's calls are for.
pub fn caller_turn() -> Option<u64> {
    CALLER.with(|c| c.get())
}

fn this_turn() -> Option<u64> {
    applying_turn()
}

static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Entry {
    /// A refusal or a question you kept: listed, nothing to undo.
    pub fn note(what: impl Into<String>) -> Entry {
        Entry { id: next_id(), what: what.into(), at: crate::persistence::now(), notes: Vec::new(), undone: false, outcome: None, redo: Vec::new(), turn: this_turn() }
    }

    /// Not a delete: that note is in Deleted Notes, and comes back from
    /// there.
    pub fn can_undo(&self) -> bool {
        self.notes.iter().any(|t| t.after.is_some())
    }

    /// Undone: from the list or the panel, or by hand (⌘Z in the note):
    /// every note it touched is as it was before, and the ones it made
    /// are gone.
    pub fn is_undone(&self, lib: &Library) -> bool {
        self.undone
            || (self.can_undo()
                && self.notes.iter().all(|t| match &t.before {
                    None => !lib.contains(t.id),
                    Some(b) => lib.get(t.id).is_some_and(|d| d.blocks == b.blocks && d.title == b.title) && place_of(lib, t.id) == t.place_before,
                }))
    }

    /// Undone here, with what Redo needs: it can be redone, now or once
    /// the changes before it are.
    pub fn may_redo(&self) -> bool {
        self.undone && !self.redo.is_empty()
    }

    /// Undone here, and every note its Undo changed is there to change
    /// again: in the library, or able to come back out of Deleted Notes;
    /// and so is the note it goes under.
    pub fn can_redo(&self) -> bool {
        let mut can = false;
        if self.may_redo() {
            crate::persistence::with_conn(|c| can = self.redo.iter().all(|r| r.can(c)));
        }
        can
    }

    /// Its `outcome`, if it's of how the change is now: an Undo's while
    /// it's undone, a Redo's while it isn't.
    pub fn said(&self, undone: bool) -> Option<String> {
        self.outcome.clone().filter(|o| undone != o.starts_with(REDONE))
    }

    /// Its copies of notes, Redo's too.
    pub fn copies_mut(&mut self) -> impl Iterator<Item = &mut Touched> {
        self.notes.iter_mut().chain(self.redo.iter_mut().map(|r| &mut r.note))
    }

    /// The blocks of note `id` the AI added or changed (top level), for
    /// the tint.
    pub fn changed_blocks(&self, id: DocId) -> Vec<BlockId> {
        self.notes.iter().find(|t| t.id == id).map(|t| changed(t.before.as_ref(), t.after.as_ref())).unwrap_or_default()
    }
}

/// The blocks in `after` that are new or different from `before`.
fn changed(before: Option<&Document>, after: Option<&Document>) -> Vec<BlockId> {
    let Some(after) = after else { return Vec::new() };
    let old = before.map(|d| d.blocks.as_slice()).unwrap_or_default();
    after.blocks.iter().filter(|b| !old.iter().any(|o| o == *b)).map(|b| b.id).collect()
}

/// How many top-level blocks differ: added, changed or removed.
fn blocks_changed(before: &Document, after: &Document) -> usize {
    let gone = before.blocks.iter().filter(|b| !after.blocks.iter().any(|a| a.id == b.id)).count();
    changed(Some(before), Some(after)).len() + gone
}

fn title_of(d: Option<&Document>) -> String {
    format!("\u{201C}{}\u{201D}", learning_skills_core::links::shown_title(&d.map(|d| d.title.text.clone()).unwrap_or_default()))
}

/// What a change did, in plain words: "Edited 3 paragraphs in “Scales”",
/// "Made “Left hand” under “Piano”", "Moved “Thumb” under “Scales”",
/// "Renamed “A” to “B”". Several in one action are joined; past three,
/// "and N more".
pub fn describe(lib: &Library, notes: &[Touched]) -> String {
    let parent_name = |p: Option<DocId>| match p {
        Some(p) => format!("under {}", title_of(lib.get(p))),
        None => "to the top".to_string(),
    };
    let mut parts: Vec<String> = Vec::new();
    for t in notes {
        match (&t.before, &t.after) {
            (None, Some(a)) => {
                let under = t.place_after.and_then(|(p, _)| p).map(|p| format!(" under {}", title_of(lib.get(p)))).unwrap_or_default();
                parts.push(format!("Made {}{under}", title_of(Some(a))));
            }
            (Some(b), Some(a)) => {
                if b.title != a.title {
                    parts.push(format!("Renamed {} to {}", title_of(Some(b)), title_of(Some(a))));
                }
                match (t.place_before, t.place_after) {
                    (Some((pb, _)), Some((pa, _))) if pb != pa => parts.push(format!("Moved {} {}", title_of(Some(a)), parent_name(pa))),
                    (Some(x), Some(y)) if x != y => parts.push(format!("Moved {} among its siblings", title_of(Some(a)))),
                    _ => {}
                }
                let n = blocks_changed(b, a);
                if n > 0 {
                    let what = if n == 1 { "1 paragraph".to_string() } else { format!("{n} paragraphs") };
                    parts.push(format!("Edited {what} in {}", title_of(Some(a))));
                }
            }
            _ => {}
        }
    }
    let more = parts.len().saturating_sub(3);
    parts.truncate(3);
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
            let mut c = p.chars();
            if let Some(f) = c.next() {
                out.extend(f.to_lowercase());
                out.push_str(c.as_str());
            }
        } else {
            out.push_str(p);
        }
    }
    if more > 0 {
        out.push_str(&format!(" and {more} more"));
    }
    out
}

/// What an undo's line says when it couldn't simply put everything
/// back: "Undone; both versions kept in “T”" (a block you and the AI
/// both changed), "Undone, except “T”, which you changed since". `None`
/// when it all went back.
pub fn undo_line(lib: &Library, u: &Undone) -> Option<String> {
    line_of(lib, u, "Undone")
}

/// The same of a Redo: "Redone; both versions kept in “T”".
pub fn redo_line(lib: &Library, u: &Undone) -> Option<String> {
    line_of(lib, u, REDONE)
}

/// How a Redo's line starts.
pub const REDONE: &str = "Redone";

fn line_of(lib: &Library, u: &Undone, did: &str) -> Option<String> {
    let names = |ids: &mut dyn Iterator<Item = DocId>| {
        let mut seen: Vec<DocId> = Vec::new();
        for id in ids {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen.iter().map(|&id| title_of(lib.get(id))).collect::<Vec<_>>().join(", ")
    };
    let mut parts = Vec::new();
    if !u.twins.is_empty() {
        parts.push(format!("both versions kept in {}", names(&mut u.twins.iter().map(|t| t.0))));
    }
    if !u.kept.is_empty() {
        parts.push(format!("except {}, which you changed since", names(&mut u.kept.iter().copied())));
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join("; ");
    Some(if u.twins.is_empty() { format!("{did}, {joined}") } else { format!("{did}; {joined}") })
}

/// "14:05", local time.
pub fn clock(t: i64) -> String {
    let s = (t + crate::sidebar::utc_offset(t)).rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

/// The notes a call may change, as they were, and every note there was:
/// taken before the call, turned into an `Entry` after it.
pub struct Snapshot {
    notes: Vec<(DocId, Option<Document>, Option<Place>)>,
    ids: HashSet<DocId>,
}

fn all_ids(lib: &Library) -> Vec<DocId> {
    let mut out: Vec<DocId> = lib.roots().to_vec();
    let mut i = 0;
    while i < out.len() {
        out.extend_from_slice(lib.children(out[i]));
        i += 1;
    }
    out
}

impl Snapshot {
    pub fn take(lib: &Library, notes: &[DocId]) -> Snapshot {
        Snapshot { notes: notes.iter().map(|&id| (id, lib.get(id).cloned(), place_of(lib, id))).collect(), ids: all_ids(lib).into_iter().collect() }
    }

    /// What the call changed: the named notes that differ now, and the
    /// notes it made. `None` when it changed nothing.
    pub fn entry(self, lib: &Library) -> Option<Entry> {
        let mut notes: Vec<Touched> = self
            .notes
            .into_iter()
            .filter_map(|(id, before, place_before)| {
                let (after, place_after) = (lib.get(id).cloned(), place_of(lib, id));
                (after != before || place_after != place_before).then_some(Touched { id, before, after, place_before, place_after })
            })
            .collect();
        for id in all_ids(lib) {
            if !self.ids.contains(&id) {
                notes.push(Touched { id, before: None, after: lib.get(id).cloned(), place_before: None, place_after: place_of(lib, id) });
            }
        }
        (!notes.is_empty()).then(|| Entry { id: next_id(), what: describe(lib, &notes), at: crate::persistence::now(), notes, undone: false, outcome: None, redo: Vec::new(), turn: this_turn() })
    }
}

/// What an undo did.
#[derive(Debug, Default, PartialEq)]
pub struct Undone {
    /// Put back as they were (or merged with what changed since).
    pub restored: Vec<DocId>,
    /// Notes the AI made, removed.
    pub removed: Vec<DocId>,
    /// Left (or partly left) as they are: you wrote in a note the AI
    /// made, or changed its title again since.
    pub kept: Vec<DocId>,
    /// Blocks kept twice ("↳ also edited"): both you and the AI changed
    /// them.
    pub twins: Vec<(DocId, i64)>,
}

/// Undo `e` in `lib`.
pub fn undo_in(lib: &mut Library, e: &Entry) -> Undone {
    use learning_skills_store::{blocks_from_rows, rows_of};
    let mut out = Undone::default();
    for t in &e.notes {
        let Some(now) = lib.get(t.id).cloned() else { continue };
        match (&t.before, &t.after) {
            // The AI made it: removed, unless you wrote in it since (or
            // put notes under it).
            (None, Some(after)) => {
                if now.blocks == after.blocks && now.title == after.title && lib.children(t.id).is_empty() {
                    lib.remove(t.id);
                    out.removed.push(t.id);
                } else {
                    out.kept.push(t.id);
                }
            }
            (Some(before), Some(after)) => {
                let mut doc = now.clone();
                if now.blocks == after.blocks {
                    doc.blocks = before.blocks.clone();
                } else {
                    let (rows, twins) = learning_skills_sync::merge::merge(&rows_of(&after.blocks), &rows_of(&now.blocks), &rows_of(&before.blocks), "2", "1", "the assistant");
                    doc.blocks = blocks_from_rows(rows);
                    out.twins.extend(twins.into_iter().map(|b| (t.id, b)));
                }
                if now.title == after.title {
                    doc.title = before.title.clone();
                    // No title again: one given elsewhere since wins over
                    // that, as over a title made from the words.
                    if before.title.text.is_empty() {
                        lib.set_automatic_title(t.id, now.title.text.as_str());
                    }
                } else if before.title != after.title {
                    out.kept.push(t.id);
                }
                if doc != now {
                    lib.set_doc(t.id, doc);
                    if let Some(d) = lib.get_mut(t.id) {
                        d.modified_at = crate::persistence::now();
                    }
                    lib.mark_dirty(t.id);
                }
                // Moved by the AI: back, unless it was moved again since.
                if t.place_before != t.place_after
                    && let (Some((parent, index)), Some(after)) = (t.place_before, t.place_after)
                {
                    let back = place_of(lib, t.id) == Some(after) && parent.is_none_or(|p| lib.contains(p)) && lib.move_doc(t.id, parent, index);
                    if back {
                        lib.mark_dirty(t.id);
                    } else if !out.kept.contains(&t.id) {
                        out.kept.push(t.id);
                        continue;
                    }
                }
                out.restored.push(t.id);
            }
            _ => {}
        }
    }
    out
}

/// Undo `e` (`undo_in`, note by note), and what that changed, for Redo.
/// `uids`: the notes' uids now, those above them too. A note without one can't be named later:
/// then there's no Redo for any of it, never one for a part.
pub fn undo_keeping(lib: &mut Library, e: &Entry, uids: &std::collections::HashMap<DocId, String>) -> (Undone, Vec<Redo>) {
    let mut out = Undone::default();
    let mut redo = Vec::new();
    let mut whole = true;
    for t in &e.notes {
        let was = (lib.get(t.id).cloned(), place_of(lib, t.id));
        let one = undo_in(lib, &Entry { notes: vec![t.clone()], redo: Vec::new(), ..e.clone() });
        let now = (lib.get(t.id).cloned(), place_of(lib, t.id));
        let same = match (&was.0, &now.0) {
            (Some(a), Some(b)) => a.blocks == b.blocks && a.title == b.title && was.1 == now.1,
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            let above = |p: Option<Place>| p.and_then(|p| p.0);
            let under = [above(was.1), above(now.1)].map(|p| p.map(|p| uids.get(&p).cloned()));
            match uids.get(&t.id) {
                Some(uid) if !under.contains(&Some(None)) => redo.push(Redo {
                    uid: uid.clone(),
                    note: Touched { id: t.id, before: was.0, after: now.0, place_before: was.1, place_after: now.1 },
                    under: under.map(Option::flatten),
                    gone: None,
                }),
                _ => whole = false,
            }
        }
        out.restored.extend(one.restored);
        out.removed.extend(one.removed);
        out.kept.extend(one.kept);
        out.twins.extend(one.twins);
    }
    if !whole {
        redo.clear();
    }
    (out, redo)
}

/// Redo `e`: what its Undo did, taken back the way an Undo takes back the
/// AI's change (`undo_in`; base: just after that Undo, ours: now, theirs:
/// just before it), the last note first. What was written since is never
/// dropped. `ids`: every note's id now, by uid; the notes it removed are
/// back already (`Workspace::redo_ai_entry`).
pub fn redo_in(lib: &mut Library, e: &Entry, ids: &std::collections::HashMap<String, DocId>) -> Undone {
    let notes = e.redo.iter().rev().filter(|r| r.note.after.is_some()).filter_map(|r| r.now(ids)).collect();
    undo_in(lib, &Entry { notes, redo: Vec::new(), ..e.clone() })
}

/// Note `uid` is back with the id `new`: every copy of it in the list and
/// in the file is that note's again. `entry`, `old`: the entry being
/// redone and the id it has there.
pub fn renumber(entry: u64, uid: &str, old: DocId, new: DocId) {
    if old == new {
        return;
    }
    let mut at = vec![(entry, old)];
    if let Some(p) = file_on().then(crate::ai_undo_file::path).filter(|p| p.exists()) {
        match crate::ai_undo_file::open_at(&p).and_then(|f| crate::ai_undo_file::renumber_in(&f, uid, new)) {
            Ok(more) => at.extend(more),
            Err(e) => eprintln!("learning-skills-app: the AI's Undo list couldn't be saved: {e}"),
        }
    }
    for e in &mut journal().entries {
        for t in e.notes.iter_mut().filter(|t| at.contains(&(e.id, t.id))) {
            t.id = new;
        }
        for r in e.redo.iter_mut().filter(|r| r.uid == uid) {
            r.note.id = new;
        }
    }
}

/// The last 200 actions, newest last.
#[derive(Default)]
pub struct Journal {
    pub entries: Vec<Entry>,
}

const KEEP: usize = 200;

impl Journal {
    pub fn push(&mut self, e: Entry) {
        self.entries.push(e);
        if self.entries.len() > KEEP {
            self.entries.remove(0);
        }
    }

    /// The newest action that can be undone and isn't yet (also not by
    /// ⌘Z): its id.
    pub fn newest_to_undo(&self, lib: &Library) -> Option<u64> {
        self.entries.iter().rev().find(|e| e.can_undo() && !e.is_undone(lib)).map(|e| e.id)
    }

    /// Turn `turn`'s entries that can still be undone, newest first.
    #[cfg(test)]
    pub fn turn_to_undo(&self, turn: u64, lib: &Library) -> Vec<u64> {
        self.entries.iter().rev().filter(|e| e.turn == Some(turn) && e.can_undo() && !e.is_undone(lib)).map(|e| e.id).collect()
    }

    /// Entry `id`, to be undone: marked undone and handed back. `None` if
    /// it's gone, has nothing to undo, or is undone already.
    pub fn take_to_undo(&mut self, id: u64, lib: &Library) -> Option<Entry> {
        let e = self.entries.iter_mut().find(|e| e.id == id)?;
        if !e.can_undo() || e.is_undone(lib) {
            return None;
        }
        e.undone = true;
        Some(e.clone())
    }

    /// What undoing entry `id` left (`undo_line`), for its line, and what
    /// Redo needs.
    pub fn set_undone(&mut self, id: u64, outcome: Option<String>, redo: Vec<Redo>) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            (e.outcome, e.redo) = (outcome, redo);
        }
    }

    /// Entry `id` is redone: it can be undone again. `ids`: as for
    /// `redo_in`; its places name the notes above by the ids they have now.
    pub fn set_redone(&mut self, id: u64, outcome: Option<String>, ids: &std::collections::HashMap<String, DocId>) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            for r in &e.redo {
                let Some(now) = r.now(ids) else { continue };
                let above = |p: Option<Place>| p.and_then(|p| p.0);
                let pairs = [(above(r.note.place_before), above(now.place_before)), (above(r.note.place_after), above(now.place_after))];
                for t in e.notes.iter_mut().filter(|t| t.id == now.id) {
                    for (parent, _) in t.place_before.iter_mut().chain(&mut t.place_after) {
                        if let Some(p) = pairs.iter().find(|p| p.0 == *parent) {
                            *parent = p.1;
                        }
                    }
                }
            }
            (e.undone, e.outcome, e.redo) = (false, outcome, Vec::new());
        }
    }
}

static JOURNAL: std::sync::Mutex<Journal> = std::sync::Mutex::new(Journal { entries: Vec::new() });

pub fn journal() -> std::sync::MutexGuard<'static, Journal> {
    JOURNAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// The AI put `url` into a note, by the actions still in the list: it's
/// in a note after one and wasn't there before.
pub fn wrote_link(url: &str) -> bool {
    let has = |d: Option<&Document>| d.is_some_and(|d| learning_skills_core::links::has_address(&d.blocks, url));
    journal().entries.iter().flat_map(|e| &e.notes).any(|t| has(t.after.as_ref()) && !has(t.before.as_ref()))
}

// Kept across a quit or a crash (`ai_undo_file`, ai-undo-survives-
// restart.md). The `Journal` itself stays in memory; these write it
// through to `ai-undo.db` beside the library.

/// The file is a newer version's (`Loaded::Newer`): this session leaves
/// it as it is, and its Undo lives in memory only, as before the file.
static FILE_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether `ai-undo.db` is there to write: in the app, unless a newer
/// version's; in a test, only with a data folder of its own (never the
/// app's real one).
pub(crate) fn file_on() -> bool {
    let mine = !FILE_OFF.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    let mine = mine && crate::persistence::has_test_dir();
    mine
}

/// `e` into the list, and into `ai-undo.db` when the change it records
/// was saved (`saved`): never an Undo kept for an edit that didn't land.
pub fn keep(e: Entry, saved: bool) {
    if saved {
        write_through(&e);
    }
    journal().push(e);
}

/// Entry `id`'s undone, outcome and Redo, as they are now in the list,
/// into the file. `false`: they couldn't be written.
#[must_use]
pub fn keep_state(id: u64) -> bool {
    know_deletes(id);
    if !file_on() {
        return true;
    }
    let Some(e) = journal().entries.iter().find(|e| e.id == id).cloned() else { return true };
    let p = crate::ai_undo_file::path();
    let done = crate::ai_undo_file::open_at(&p).and_then(|f| crate::ai_undo_file::set_state_in(&f, &e, crate::persistence::now()));
    if let Err(e) = &done {
        eprintln!("learning-skills-app: the AI's Undo list couldn't be saved: {e}");
    }
    done.is_ok()
}

/// The notes entry `id`'s Undo removed are deleted in the library now:
/// each with that delete's clock (`Redo::gone`).
fn know_deletes(id: u64) {
    let new = |r: &Redo| r.note.after.is_none() && r.gone.is_none();
    let mut j = journal();
    let Some(e) = j.entries.iter_mut().find(|e| e.id == id).filter(|e| e.redo.iter().any(new)) else { return };
    // (Its own connection: a save may just be ending on the usual one.)
    let Ok(conn) = crate::persistence::open() else { return };
    for r in e.redo.iter_mut().filter(|r| new(r)) {
        r.gone = learning_skills_store::trash::deleted_at(&conn, &r.uid).ok().flatten();
    }
}

thread_local! {
    /// Entries undone or redone while the notes couldn't be saved.
    static UNSAVED: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Entry `id` was undone or redone, but the notes couldn't be saved: the
/// file keeps what the saved notes have, until a save works.
pub fn keep_state_later(id: u64) {
    UNSAVED.with(|u| u.borrow_mut().push(id));
}

/// The notes are saved, all of them (`persistence::saved_ok`).
pub fn notes_saved() {
    for id in UNSAVED.with(|u| std::mem::take(&mut *u.borrow_mut())) {
        let _ = keep_state(id);
    }
}

/// The entries that touched note `note`, written again (their copies of
/// it changed: a recording that ended, `recording`).
pub fn keep_touching(note: DocId) {
    let entries: Vec<Entry> = journal().entries.iter().filter(|e| e.notes.iter().chain(e.redo.iter().map(|r| &r.note)).any(|t| t.id == note)).cloned().collect();
    for e in &entries {
        write_through(e);
    }
}

fn write_through(e: &Entry) {
    if !file_on() {
        return;
    }
    let p = crate::ai_undo_file::path();
    let mut out = Ok(());
    crate::persistence::with_conn(|lib| out = crate::ai_undo_file::open_at(&p).and_then(|f| crate::ai_undo_file::save_in(&f, lib, e, false, crate::persistence::now())));
    if let Err(e) = out {
        eprintln!("learning-skills-app: the AI's Undo list couldn't be saved: {e}");
    }
}

thread_local! {
    /// The launch's line about the file, until the first window takes it:
    /// in memory, since nothing about it goes into `library.db`.
    static LOAD_NOTICE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// At launch, before any window: the list as it was kept, and ids and
/// turns from after the largest stored, so a new turn's Undo All never
/// takes an old turn's entries. An unreadable file: an empty list, the
/// file set aside, the line said once. A newer version's: left as it is,
/// not written this session, the line said once.
pub fn load_at_start() {
    match crate::ai_undo_file::load_at(&crate::ai_undo_file::path()) {
        crate::ai_undo_file::Loaded::Entries(entries) => restore(entries),
        crate::ai_undo_file::Loaded::SetAside(aside) => {
            eprintln!("learning-skills-app: the AI's Undo list couldn't be read; set aside as {}", aside.display());
            LOAD_NOTICE.with(|n| *n.borrow_mut() = Some(crate::ai_undo_file::UNREADABLE.to_string()));
        }
        crate::ai_undo_file::Loaded::Newer => {
            FILE_OFF.store(true, std::sync::atomic::Ordering::Relaxed);
            LOAD_NOTICE.with(|n| *n.borrow_mut() = Some(crate::ai_undo_file::NEWER.to_string()));
        }
    }
}

/// `entries` (oldest first) as the list, the counters after them.
pub fn restore(entries: Vec<Entry>) {
    let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
    let next_turn = entries.iter().filter_map(|e| e.turn).max().unwrap_or(0) + 1;
    NEXT_ID.fetch_max(next_id, std::sync::atomic::Ordering::Relaxed);
    NEXT_TURN.fetch_max(next_turn, std::sync::atomic::Ordering::Relaxed);
    let mut j = journal();
    j.entries = entries;
    let over = j.entries.len().saturating_sub(KEEP);
    j.entries.drain(..over);
}

/// Tests: the launch has `msg` to say about the file.
#[cfg(test)]
pub fn load_notice_for_tests(msg: &str) {
    LOAD_NOTICE.with(|n| *n.borrow_mut() = Some(msg.to_string()));
}

/// The launch's line about the file, if one is left, taken.
pub fn take_load_notice() -> Option<String> {
    LOAD_NOTICE.with(|n| n.borrow_mut().take())
}

/// Notes deleted for good (by their uids, and their ids here): their
/// text leaves the file and the list, and the entries that touched them
/// say so and can't be undone for them.
pub fn forget_for_good(uids: &[String], ids: &[DocId]) {
    crate::waiting::forget_notes_of(uids);
    crate::waiting::forget_asides();
    let mut gone: Vec<(u64, DocId)> = Vec::new();
    if let Some(p) = file_on().then(crate::ai_undo_file::path).filter(|p| p.exists()) {
        match crate::ai_undo_file::open_at(&p).and_then(|f| crate::ai_undo_file::strip_in(&f, uids)) {
            Ok(g) => gone = g,
            Err(e) => eprintln!("learning-skills-app: the AI's Undo list couldn't drop a deleted note: {e}"),
        }
    }
    let mut j = journal();
    for e in &mut j.entries {
        let before = e.notes.len();
        e.notes.retain(|t| !ids.contains(&t.id) && !gone.contains(&(e.id, t.id)));
        e.redo.retain(|r| !uids.contains(&r.uid) && !(uids.is_empty() && ids.contains(&r.note.id)));
        if e.notes.len() != before {
            e.what = crate::ai_undo_file::gone_words(&e.what, e.notes.is_empty());
        }
    }
}

/// A sync round removed notes `gone` (in the library before it, not
/// after). With Deleted Notes off they're gone for good, as a delete made
/// here would be: their text leaves the file and the list. On, they're in
/// Deleted Notes, and Empty strips them later.
pub fn after_pulled_deletes(gone: &[DocId]) {
    if gone.is_empty() || crate::trash_ui::on() {
        return;
    }
    let mut uids = Vec::new();
    if let Some(p) = file_on().then(crate::ai_undo_file::path).filter(|p| p.exists()) {
        match crate::ai_undo_file::open_at(&p).and_then(|f| crate::ai_undo_file::uids_of_in(&f, gone)) {
            Ok(u) => uids = u,
            Err(e) => eprintln!("learning-skills-app: the AI's Undo list couldn't be read for a deleted note: {e}"),
        }
    }
    forget_for_good(&uids, gone);
    crate::waiting::forget_missing_notes();
}

/// Notes in `before` that `after` hasn't.
pub fn gone_between(before: &Library, after: &Library) -> Vec<DocId> {
    all_ids(before).into_iter().filter(|&id| !after.contains(id)).collect()
}

/// Tests only: the counters as a fresh launch has them, before
/// `load_at_start` moves them past what the file holds.
#[cfg(test)]
pub(crate) fn as_at_launch() {
    FILE_OFF.store(false, std::sync::atomic::Ordering::Relaxed);
    NEXT_ID.store(1, std::sync::atomic::Ordering::Relaxed);
    NEXT_TURN.store(1, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
pub(crate) mod tests;
