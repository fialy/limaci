//! The trash (`docs/design/trash.md`): deleted notes listed from their
//! tombstones, restored with their uid, slug and blocks, emptied on this
//! device only. The store does the work (`learning_skills_store::trash`).

use crate::ai_levels::has_chats;
use crate::{Engine, EngineError};
use learning_skills_store::ai_marks::{self, AiLevel};
use learning_skills_store::trash::{self, RestoreError};
pub use learning_skills_store::trash::Emptied;

/// A note in the trash.
#[derive(Debug, Clone, PartialEq)]
pub struct TrashedNote {
    pub uid: String,
    pub title: String,
    /// Its parent when it was deleted: trashed too, gone, or `None` at
    /// the top level. A restore puts it back there if that note is here.
    pub parent_uid: Option<String>,
    /// When it was deleted (ms since 1970).
    pub deleted_at_ms: u64,
    /// The clock of its delete: what `empty_trash` was shown.
    pub deleted_hlc: String,
}

/// A delete as a row of Deleted Notes showed it: "Empty" hides only these.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenDelete {
    pub uid: String,
    pub deleted_hlc: String,
}

/// A row of Deleted Notes: a deleted note, and how many of the notes under
/// it went with it (they have no row of their own, as on the Mac).
#[derive(Debug, Clone, PartialEq)]
pub struct DeletedNote {
    pub uid: String,
    pub title: String,
    pub notes_under: u32,
    /// When it was deleted (ms since 1970).
    pub deleted_at_ms: u64,
    /// The deletes this row stands for: itself and those under it.
    pub seen: Vec<SeenDelete>,
}

/// The words for "Empty Trash" (trash.md §4): it never promises the text
/// is gone, nor says when it will be (nothing removes it yet).
pub const EMPTY_TRASH_DETAIL: &str =
    "Removes these from the list. Their text, pictures and files aren\u{2019}t deleted yet.";

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Engine {
    /// Notes deleted in the last 30 days (here or on another device), the
    /// latest first.
    pub fn trashed_notes(&self) -> Result<Vec<TrashedNote>, EngineError> {
        self.with(|s| {
            Ok(trash::trashed(&s.conn, now_ms())?
                .into_iter()
                .map(|t| TrashedNote { uid: t.uid, title: t.title, parent_uid: t.parent_uid, deleted_at_ms: t.deleted_ms, deleted_hlc: t.deleted_hlc })
                .collect())
        })
    }

    /// Deleted Notes' rows, the latest deleted first. Empty on a device
    /// that was never paired: its deletes leave nothing to restore
    /// (`is_paired`).
    pub fn deleted_notes(&self) -> Result<Vec<DeletedNote>, EngineError> {
        self.with(|s| {
            Ok(trash::rows_of(&trash::trashed(&s.conn, now_ms())?)
                .into_iter()
                .map(|r| DeletedNote {
                    uid: r.uid,
                    title: r.title,
                    notes_under: r.under as u32,
                    deleted_at_ms: r.deleted_ms,
                    seen: r.shown.into_iter().map(|(uid, deleted_hlc)| SeenDelete { uid, deleted_hlc }).collect(),
                })
                .collect())
        })
    }

    /// "Empty": the deletes `seen` (every row's, as shown when it was
    /// pressed) aren't listed any more, as `empty_trash`.
    pub fn empty_deleted_notes(&self, seen: Vec<SeenDelete>) -> Result<Emptied, EngineError> {
        let rows: Vec<(String, String)> = seen.into_iter().map(|d| (d.uid, d.deleted_hlc)).collect();
        self.with(|s| Ok(trash::empty(&s.conn, &rows)?))
    }

    /// Bring `uid` back, with every note under it still in the trash.
    /// Returns the uids brought back, parents first. One that comes back
    /// locked cuts the chats, in the same transaction, as a lock does and
    /// as one brought back by a sync does (`LockedNotes::newly_locked`): a
    /// chat from before its delete may quote it, whether the lock is its
    /// own or from a note above it.
    pub fn restore_note(&self, uid: String) -> Result<Vec<String>, EngineError> {
        self.with(|s| {
            // One transaction: a failure part-way leaves the trash as it was.
            let tx = s.conn.unchecked_transaction()?;
            let back = match trash::restore(&tx, &uid, now_ms()) {
                Ok(back) => back,
                Err(RestoreError::NotTrashed) => return Err(EngineError::NotFound),
                Err(RestoreError::Db(e)) => return Err(e.into()),
                Err(e) => return Err(EngineError::Other { message: e.to_string() }),
            };
            let after = ai_marks::levels_in(&tx)?;
            let closed = back.iter().any(|u| after.of(u) == AiLevel::Locked);
            if closed && has_chats(&tx)? {
                learning_skills_store::chat::cut_chats_in(&tx)?;
            }
            tx.commit()?;
            // The restored notes are new here: read in.
            s.reread_library()?;
            // A recording that ended while its note was deleted goes in now,
            // or, if that fails, at the next launch.
            _ = s.settle_recordings();
            Ok(back)
        })
    }

    /// "Empty Trash": the notes `shown` (as listed when it was pressed)
    /// aren't listed any more. If the list changed meanwhile, nothing is
    /// hidden: `Emptied::Changed`. Only this device; nothing is sent and no
    /// text is removed (`EMPTY_TRASH_DETAIL`).
    pub fn empty_trash(&self, shown: &[TrashedNote]) -> Result<Emptied, EngineError> {
        let rows: Vec<(String, String)> = shown.iter().map(|t| (t.uid.clone(), t.deleted_hlc.clone())).collect();
        self.with(|s| Ok(trash::empty(&s.conn, &rows)?))
    }
}
