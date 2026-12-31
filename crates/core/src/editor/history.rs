//! A note's undo and redo apart from its editor, while another note is
//! shown there (`src/kept_undo.rs`). In memory only.

use super::{Core, Snap, doc_bytes, end_recording};
use crate::{BlockId, BlockKind, Document};
use std::sync::Arc;

/// Undo and redo steps, and the note's text they were left at: they fit
/// that text only (`Core::put_history`).
pub struct History {
    doc: Document,
    undo: Vec<Arc<Snap>>,
    redo: Vec<Arc<Snap>>,
    bytes: usize,
}

impl History {
    /// About what it takes in memory.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// `Core::end_recording`, for a note not shown when its recording ends.
    pub fn end_recording(&mut self, id: BlockId, kind: &BlockKind, name: &str) {
        end_recording(&mut self.doc.blocks, id, kind, name);
        for s in self.undo.iter_mut().chain(&mut self.redo) {
            if s.doc.blocks.iter().any(|b| b.id == id && b.kind.is_recording()) {
                end_recording(&mut Arc::make_mut(s).doc.blocks, id, kind, name);
            }
        }
    }
}

impl Core {
    /// The note was renamed (the sidebar, its title). No undo step of its
    /// own, so the steps from before take the new title too: ⌘Z of the
    /// text must not bring the old one back. A step that changed the
    /// title itself (a spelling, the AI's edit) keeps what it had.
    pub fn rename(&mut self, title: &str) {
        let old = std::mem::replace(&mut self.doc.title, crate::RichText::plain(title));
        let kept = self.group.iter_mut().flat_map(|(_, redo)| redo.iter_mut());
        for s in self.undo.iter_mut().chain(&mut self.redo).chain(kept).filter(|s| s.doc.title == old) {
            Arc::make_mut(s).doc.title = self.doc.title.clone();
        }
        self.touch();
    }

    /// This note's undo and redo, taken out as the note is left. Over
    /// `limit` bytes, the steps furthest from the text go, undo's first.
    /// `None` when there's nothing left to keep.
    pub fn take_history(&mut self, limit: usize) -> Option<History> {
        self.end_group();
        self.last_edit = None;
        let (mut undo, mut redo) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.redo));
        let mut bytes = doc_bytes(&self.doc) + undo.iter().chain(&redo).map(|s| s.bytes).sum::<usize>();
        for steps in [&mut undo, &mut redo] {
            let mut cut = 0;
            while bytes > limit && cut < steps.len() {
                bytes -= steps[cut].bytes;
                cut += 1;
            }
            steps.drain(..cut);
        }
        (!undo.is_empty() || !redo.is_empty()).then(|| History { doc: self.doc.clone(), undo, redo, bytes })
    }

    /// `h` back in a note just shown, if the note is exactly as it was
    /// left (its times aside); otherwise `h` goes, so no step can bring
    /// old text back over a change made meanwhile. Whether it went in.
    pub fn put_history(&mut self, h: History) -> bool {
        let (was, now) = (&h.doc, &self.doc);
        if was.title != now.title || was.icon != now.icon || was.cover != now.cover || was.blocks != now.blocks {
            return false;
        }
        self.end_group();
        (self.undo, self.redo) = (h.undo, h.redo);
        true
    }
}
