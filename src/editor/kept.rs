//! What this app last copied, as blocks. The clipboard has the words, for
//! any app, and a token in its metadata: while it's there, a paste here puts
//! the blocks. Anything copied since, by any app, takes the token away. In
//! memory only: after a quit, a paste puts the words.

use gpui::{App, ClipboardItem};
use learning_skills_core::{BlockId, Clip};
use std::cell::RefCell;

/// ⌘X, or anything else that would delete or replace a selection, over a recording without its file yet.
pub(super) const UNFINISHED: &str = "Nothing was changed: a recording in the selection isn\u{2019}t finished.";

impl super::Editor {
    /// Whether what's selected holds a recording without its file yet, or
    /// the one Record Again is recording into (it has its old file
    /// meanwhile): nothing may delete or replace it. Within one block
    /// nothing's looked up, so typing costs nothing more.
    pub(crate) fn holds_unfinished(&self) -> bool {
        self.core.sel.is_some_and(|s| s.anchor.block != s.caret.block && self.core.unfinished_recording_in(s))
    }

    /// `holds_unfinished`, and says so: the caller changes nothing.
    pub(super) fn keeps_unfinished(&mut self, cx: &mut gpui::Context<Self>) -> bool {
        let holds = self.holds_unfinished();
        if holds {
            self.show_notice(UNFINISHED.into(), cx);
        }
        holds
    }

    /// Remove on a recording without a file: an empty paragraph in its
    /// place, one undo step. Nothing happens to one that ended meanwhile.
    pub(super) fn remove_unfinished(&mut self, id: BlockId, cx: &mut gpui::Context<Self>) {
        let Some(at) = self.core.doc.blocks.iter().position(|b| b.id == id && b.kind.is_recording()) else { return };
        self.core.checkpoint();
        self.core.doc.blocks[at].kind = learning_skills_core::BlockKind::Text;
        cx.notify();
    }

    /// The same for one that may run on another device: asked first.
    pub(super) fn ask_remove_unfinished(&mut self, id: BlockId, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        let answer = window.prompt(gpui::PromptLevel::Warning, REMOVE_QUESTION, Some(REMOVE_DETAIL), &remove_buttons(), cx);
        cx.spawn(async move |ed, cx| {
            let chosen = answer.await.ok().and_then(|i| remove_buttons().into_iter().nth(i));
            if chosen.is_some_and(|b| b.label().as_ref() == "Remove") {
                let _ = ed.update(cx, |ed, cx| ed.remove_unfinished(id, cx));
            }
        })
        .detach();
    }
}

pub(crate) const REMOVE_QUESTION: &str = "Remove this recording from the note?";
pub(crate) const REMOVE_DETAIL: &str = "It may still be recording on another device. Removing it stops that recording and leaves it out of the note.";

/// Cancel first: Return presses it (`delete_buttons`).
fn remove_buttons() -> [gpui::PromptButton; 2] {
    [gpui::PromptButton::new("Cancel"), gpui::PromptButton::new("Remove")]
}

const TOKEN: &str = "limaci-blocks:";

thread_local! {
    static KEPT: RefCell<Option<(String, Clip)>> = const { RefCell::new(None) };
}

/// `clip` on the clipboard; its blocks kept unless it's from a read-only
/// text, whose blocks are `reply` (an AI reply's pictures may be temporary
/// files, or on the web).
pub(super) fn copy(clip: Clip, reply: Option<&[learning_skills_core::Block]>, cx: &mut App) {
    if clip.text.is_empty() {
        return;
    }
    // A reply's drawn SVG: its source, never its file's path.
    let text = match reply {
        Some(blocks) => crate::reply_pictures::copied(clip.text.clone(), blocks),
        None => crate::reply_pictures::for_copy(clip.text.clone()),
    };
    if reply.is_some() || clip.blocks.is_empty() {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        return;
    }
    let token = format!("{TOKEN}{:x}", learning_skills_core::block::random_block_id());
    cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(text, token.clone()));
    KEPT.with(|k| *k.borrow_mut() = Some((token, clip)));
}

/// The blocks for `item`, if it's what was last copied here.
pub(super) fn of(item: &ClipboardItem) -> Option<Clip> {
    let token = item.metadata()?;
    KEPT.with(|k| k.borrow().as_ref().filter(|(t, _)| t == token).map(|(_, c)| c.clone()))
}
