//! ⌘Z across notes (docs/design/undo-history.md §3): a note left keeps its
//! undo and redo here until it's shown again, in any pane or window. By
//! slug, as a deleted note's id can be another note's later. They go back
//! only into the text they were left at (`Core::put_history`): changed
//! meanwhile (a sync, the AI, another window, a rename), they're dropped.
//! In memory only, and never read by the AI.

use crate::editor::Editor;
use crate::shared::Shared;
use gpui::{App, Entity};
use learning_skills_core::editor::{History, UNDO_BYTES};
use learning_skills_core::{BlockId, BlockKind, DocId, Library};
use std::collections::VecDeque;

/// At most this many notes' undo is kept...
const NOTES: usize = 20;
/// ...taking about this much together. The note open has its own limit.
const BYTES: usize = UNDO_BYTES;

/// The undo of notes not shown now, the one left longest ago first.
#[derive(Default)]
pub struct KeptUndo(VecDeque<(String, History)>);

impl KeptUndo {
    fn keep(&mut self, slug: String, h: History) {
        self.keep_within(slug, h, NOTES, BYTES);
    }

    fn keep_within(&mut self, slug: String, h: History, notes: usize, bytes: usize) {
        self.0.retain(|(s, _)| *s != slug);
        self.0.push_back((slug, h));
        let mut total: usize = self.0.iter().map(|(_, h)| h.bytes()).sum();
        while self.0.len() > notes || total > bytes {
            let Some((_, h)) = self.0.pop_front() else { break };
            total -= h.bytes();
        }
    }

    fn take(&mut self, slug: &str) -> Option<History> {
        let i = self.0.iter().position(|(s, _)| s == slug)?;
        self.0.remove(i).map(|(_, h)| h)
    }

    /// A deleted note's undo goes: restored, it starts with none.
    pub fn forget_gone(&mut self, lib: &Library) {
        self.0.retain(|(s, _)| lib.id_for_slug(s).is_some());
    }

    /// The recording into note `slug` ended while it wasn't shown.
    pub fn end_recording(&mut self, slug: &str, block: BlockId, kind: &BlockKind, name: &str) {
        for (_, h) in self.0.iter_mut().filter(|(s, _)| s == slug) {
            h.end_recording(block, kind, name);
        }
    }
}

/// `editor` is about to show note `next`, or to go: its note's undo is
/// kept. The same note shown again (a sync round changed it) isn't left:
/// it starts with none.
pub fn leave(shared: &Entity<Shared>, editor: &Entity<Editor>, next: Option<DocId>, cx: &mut App) {
    let left = editor.update(cx, |ed, _| Some((ed.shows.take()?, ed.core.take_history(BYTES)?)));
    shared.update(cx, |sh, _| {
        if let Some((slug, h)) = left {
            if next.and_then(|n| sh.library.slug(n)) == Some(slug.as_str()) {
                sh.kept_undo.take(&slug);
            } else {
                sh.kept_undo.keep(slug, h);
            }
        }
        sh.kept_undo.forget_gone(&sh.library);
    });
}

/// `editor` shows note `id` now: its undo is back, if it still fits.
pub fn back(shared: &Entity<Shared>, editor: &Entity<Editor>, id: Option<DocId>, cx: &mut App) {
    let slug = id.and_then(|id| shared.read(cx).library.slug(id)).map(str::to_string);
    let kept = slug.as_deref().and_then(|s| shared.update(cx, |sh, _| sh.kept_undo.take(s)));
    editor.update(cx, |ed, _| {
        ed.shows = slug;
        if let Some(h) = kept {
            ed.core.put_history(h);
        }
    });
}

#[cfg(test)]
#[path = "kept_undo_tests.rs"]
mod tests;
