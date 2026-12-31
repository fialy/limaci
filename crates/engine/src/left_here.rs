//! What this device has that the Mac hasn't confirmed: for Settings'
//! "Everything is on your Mac". Read only, from what sync keeps already.

use crate::{Engine, EngineError};
use learning_skills_store::{assets, files, log, read_meta_in};

/// Everything made here that isn't on the Mac yet. All zero says so only
/// while `known`, and only as of the last round that worked: whether one
/// did is the app's to say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LeftHere {
    /// This device can tell: its changes are recorded for sync, and it
    /// isn't sending its notes again to a Mac that lost some.
    pub known: bool,
    /// Changes to notes, study sessions and AI access.
    pub changes: u32,
    /// Changes to chats.
    pub chat_changes: u32,
    /// Chats with something that's never sent: from before chats synced,
    /// or not sent yet.
    pub chats_here: u32,
    /// Recordings that aren't in their note yet: running, cut off, or
    /// ended and not put in.
    pub recordings_not_in_notes: u32,
    /// Sound that's only here, its note or its place in it deleted.
    pub recordings_without_note: u32,
    /// Finished recordings whose sound hasn't gone.
    pub recordings: u32,
    pub pictures: u32,
    pub files: u32,
}

impl Engine {
    /// What the Mac hasn't confirmed. An error, never a zero, when
    /// something here can't be read.
    pub fn left_here(&self) -> Result<LeftHere, EngineError> {
        self.with(|s| {
            // Else memory may hold what isn't stored, and so isn't counted.
            s.writable()?;
            let c = &s.conn;
            let (waiting, without_note) = s.recordings_out()?;
            let mut l = LeftHere {
                known: log::enabled(c) && read_meta_in(c, log::META_RESTATING).is_none(),
                recordings_not_in_notes: waiting,
                recordings_without_note: without_note,
                ..LeftHere::default()
            };
            // One the Mac took stays until it comes back in a pull: counted
            // till then, as `pending` does.
            (l.changes, l.chat_changes) = c.query_row(
                "SELECT coalesce(sum(kind NOT LIKE 'chat%'), 0), coalesce(sum(kind LIKE 'chat%'), 0) FROM pending_changes",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            l.chats_here = learning_skills_store::chat::chats_kept_here(c)?;
            for a in assets::to_push(c)? {
                let n = if files::from_wire(&a.name).is_some() {
                    &mut l.files
                } else if assets::is_recording(a.name.rsplit_once('.').map_or("", |(_, e)| e)) {
                    &mut l.recordings
                } else {
                    &mut l.pictures
                };
                *n += 1;
            }
            Ok(l)
        })
    }
}
