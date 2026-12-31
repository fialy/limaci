//! One block edited in memory with the Mac's typing rules: the iPhone's
//! rich field calls these instead of copying them into Swift.
//!
//! A `BlockEdit` holds a one-block `Core`, so typing takes the marks the
//! desktop's would (a link or code span doesn't extend past its end), B,
//! I and code toggle as on the Mac, and `**x**` becomes bold. Offsets are
//! UTF-16 units, UIKit's; an offset inside a surrogate pair goes back to
//! its start. Nothing is saved until `Engine::save_block_edit`, which goes
//! through `set_block_runs` against the runs last saved (or opened), so a
//! sync's edit to the open block is kept beside it, never dropped.
//!
//! The block's kind isn't changed here: `# `, `- ` and the kind menu stay
//! with `set_block_kind`, as today.

use crate::{Engine, EngineError, Run};
use learning_skills_core::{BlockId, BlockKind, Core, Document, Marks, Pos, RichText, Sel};

/// A mark the format bar toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Code,
    Strike,
}

impl Mark {
    pub(crate) fn get(self) -> fn(&Marks) -> bool {
        match self {
            Mark::Bold => |m| m.bold,
            Mark::Italic => |m| m.italic,
            Mark::Code => |m| m.code,
            Mark::Strike => |m| m.strike,
        }
    }

    pub(crate) fn set(self) -> fn(&mut Marks, bool) {
        match self {
            Mark::Bold => |m, v| m.bold = v,
            Mark::Italic => |m, v| m.italic = v,
            Mark::Code => |m, v| m.code = v,
            Mark::Strike => |m, v| m.strike = v,
        }
    }
}

/// Which marks the format bar shows as on, asked in one go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarksOn {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
}

/// The byte offset of UTF-16 offset `u` in `s`: clamped to the end, and
/// back to the start of a character it falls inside.
pub(crate) fn byte_at(s: &str, u: u32) -> usize {
    let mut n = 0u32;
    for (i, c) in s.char_indices() {
        let w = c.len_utf16() as u32;
        if n + w > u {
            return i;
        }
        n += w;
    }
    s.len()
}

/// The UTF-16 offset of byte offset `b` in `s`.
pub(crate) fn units(s: &str, b: usize) -> u32 {
    s[..s.floor_char_boundary(b.min(s.len()))].encode_utf16().count() as u32
}

/// One block open for editing, in memory.
pub struct BlockEdit {
    uid: String,
    id: BlockId,
    core: Core,
    /// The runs last saved (or opened): the base of the next save.
    base: Vec<Run>,
    /// The library's assets folder: a typed `file:` link is kept only for
    /// an attachment there, as the save keeps it.
    assets: std::path::PathBuf,
    /// The kind last saved (or opened): a marker typed since changes it.
    base_kind: BlockKind,
    /// Opened as a to-do: no step of the edit changes its kind (a marker
    /// is read only in a paragraph or an empty bullet).
    opened_todo: bool,
    /// The number the block has, or would have as a numbered item, at its
    /// place when opened (a `1. ` typed into a paragraph says it too).
    number: u32,
}

impl BlockEdit {
    /// `b` alone, open in memory, the caret at its start.
    pub(crate) fn over(uid: String, mut b: learning_skills_core::Block, base: Vec<Run>, assets: std::path::PathBuf, number: u32) -> Self {
        b.children.clear();
        b.depth = 0;
        let (id, base_kind) = (b.id, b.kind.clone());
        let mut core = Core::new(Document { blocks: vec![b], ..Default::default() });
        core.sel = Some(Sel::caret(Pos { block: id, offset: 0 }));
        let opened_todo = matches!(base_kind, BlockKind::Todo { .. });
        BlockEdit { uid, id, core, base, assets, base_kind, opened_todo, number }
    }

    /// The block's kind now, as stored.
    pub(crate) fn stored_kind(&self) -> BlockKind {
        self.core.doc.blocks[0].kind.clone()
    }

    fn str(&self) -> &str {
        &self.core.doc.blocks[0].text.text
    }

    fn pos(&self, u: u32) -> Pos {
        Pos { block: self.id, offset: byte_at(self.str(), u) }
    }

    /// The block's text.
    pub fn text(&self) -> String {
        self.str().to_string()
    }

    /// The block's text as runs.
    pub fn runs(&self) -> Vec<Run> {
        crate::runs_of(&self.core.doc.blocks[0].text)
    }

    /// The selection, start and end, in UTF-16 units.
    pub fn caret(&self) -> (u32, u32) {
        let s = self.str();
        let sel = self.core.sel.unwrap_or(Sel::caret(Pos { block: self.id, offset: 0 }));
        let (a, b) = (units(s, sel.anchor.offset), units(s, sel.caret.offset));
        (a.min(b), a.max(b))
    }

    /// Select `start..end` (a caret when equal). Moving it forgets a mark
    /// toggled for the text typed next, and what's typed after it is an
    /// undo step of its own.
    pub fn select(&mut self, start: u32, end: u32) {
        let sel = Sel { anchor: self.pos(start), caret: self.pos(end) };
        if self.core.sel != Some(sel) {
            self.core.pending_marks = None;
            self.core.reset_coalesce();
        }
        self.core.sel = Some(sel);
    }

    /// Replace `start..end` with `text` (a key, a paste, the input
    /// method's replacement). It takes the marks before it, or the ones
    /// toggled at that caret; the caret goes after it. No Markdown
    /// shortcuts: call `after_typing` once the text is final.
    pub fn replace(&mut self, start: u32, end: u32, text: &str) {
        let (a, b) = (self.pos(start.min(end)).offset, self.pos(start.max(end)).offset);
        let at_caret = a == b && self.core.sel == Some(Sel::caret(Pos { block: self.id, offset: a }));
        if !at_caret {
            self.core.pending_marks = None;
        }
        self.core.replace_in_block(self.id, a..b, text);
    }

    /// Toggle `mark` on the selection, or, at a caret, for the text typed
    /// next.
    pub fn toggle(&mut self, mark: Mark) {
        // The bold words typed next go in one step, apart from those before.
        self.core.reset_coalesce();
        self.core.toggle_mark(mark.get(), mark.set());
    }

    /// Whether the format bar shows `mark` as on: all of the selection
    /// has it, or, at a caret, the text typed next will.
    pub fn has(&self, mark: Mark) -> bool {
        match self.core.sel {
            Some(sel) if sel.is_collapsed() => {
                let m = self.core.pending_marks.clone().unwrap_or_else(|| self.core.doc.blocks[0].text.marks_at(sel.caret.offset));
                mark.get()(&m)
            }
            _ => self.core.has_mark(mark.get()),
        }
    }

    /// Back one step, as ⌘Z on the Mac (core's own undo): the words, their
    /// marks, the block's kind and the selection together. `false`: nothing
    /// to undo. The steps are the edit's own, since it was opened. Ask
    /// `Engine::block_edit_current` first: past another device's change
    /// they'd bring stale words back.
    pub fn undo(&mut self) -> bool {
        self.step(Core::undo)
    }

    /// Forward one step undone.
    pub fn redo(&mut self) -> bool {
        self.step(Core::redo)
    }

    /// One step that changes something: a step that left the block as it
    /// was (nothing typed over nothing) isn't one the person made.
    fn step(&mut self, go: fn(&mut Core) -> bool) -> bool {
        let was = self.core.doc.clone();
        while go(&mut self.core) {
            if self.core.doc != was {
                return true;
            }
        }
        false
    }

    pub fn can_undo(&self) -> bool {
        self.core.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.core.can_redo()
    }

    /// `has` for every mark.
    pub fn marks_on(&self) -> MarksOn {
        MarksOn { bold: self.has(Mark::Bold), italic: self.has(Mark::Italic), code: self.has(Mark::Code), strike: self.has(Mark::Strike) }
    }

    /// The link box's Save and Remove: `start..end` links to `target`
    /// (`None`: it stops being a link), its words and other marks kept. With
    /// `text`, that goes in its place first (a new link's words, with the
    /// marks typing there would take) and the caret goes after it; without,
    /// the selection stays. One undo step.
    /// `false`, and nothing changed: no words to link, a line break in
    /// `text`, right after a `!` (Markdown would read a picture), or a new
    /// target the save would refuse or take off (the gate a typed link goes
    /// through; no limit on its length but the save's).
    pub fn set_link(&mut self, start: u32, end: u32, text: Option<&str>, target: Option<&str>) -> bool {
        let (a, b) = (self.pos(start.min(end)).offset, self.pos(start.max(end)).offset);
        let block = &self.core.doc.blocks[0];
        let words = text.unwrap_or(&block.text.text[a..b]);
        let blank = if target.is_some() || text.is_some() { words.trim().is_empty() } else { words.is_empty() };
        if matches!(block.kind, BlockKind::Code { .. }) || blank || text.is_some_and(|t| t.contains(['\n', '\r'])) {
            return false;
        }
        let target = target.map(str::trim);
        if let Some(t) = target {
            if block.text.text[..a].ends_with('!') {
                return false;
            }
            let there = block.text.spans().any(|(_, m)| m.link.as_deref() == Some(t));
            let run = Run { text: "x".into(), bold: false, italic: false, code: false, strike: false, link: Some(t.into()), web: false };
            if !there && (crate::checked_links(&[run], &RichText::default()).is_err() || crate::new_link_refused(&self.assets, t)) {
                return false;
            }
        }
        let mut marks = self.core.pending_marks.clone().unwrap_or_else(|| block.text.marks_at(a));
        self.core.reset_coalesce();
        self.core.checkpoint();
        let rt = &mut self.core.doc.blocks[0].text;
        match text {
            Some(t) => {
                marks.link = target.map(Into::into);
                let mut ins = RichText::default();
                ins.push(t, marks);
                rt.replace(a..b, &ins);
                self.core.sel = Some(Sel::caret(Pos { block: self.id, offset: a + t.len() }));
            }
            None => rt.update_marks(a..b, |m| m.link = target.map(Into::into)),
        }
        self.core.pending_marks = None;
        true
    }

    /// The block's kind now: as opened, or as a marker typed since made it.
    pub fn kind(&self) -> crate::BlockKindView {
        use crate::BlockKindView as V;
        match &self.core.doc.blocks[0].kind {
            BlockKind::Text => V::Paragraph,
            BlockKind::Heading { level } => V::Heading { level: *level },
            BlockKind::Bullet => V::Bullet,
            BlockKind::Ordered => V::Ordered { number: self.number },
            BlockKind::Todo { done } => V::Todo { done: *done },
            BlockKind::Quote => V::Quote,
            BlockKind::Callout => V::Callout,
            BlockKind::Code { lang } => V::Code { lang: lang.clone() },
            // Not opened for editing (`runs_editable`); named, not drawn.
            k => V::Other { label: format!("{k:?}") },
        }
    }

    /// The Mac's typing rules for the text just typed, as core's
    /// `after_typing` runs them: a block marker typed first in a paragraph
    /// (`# `…`###### `, `- `, `* `, `+ `, `1. ` or `1) `, `> `, `[] `,
    /// `[ ] `, `[x] `, the space last; a box also as all of an empty
    /// bullet) turns it into that kind, the marker gone and the caret at its
    /// start (`kind` says which); the inline shortcuts (`**bold**`,
    /// `` `code` ``, `~~strike~~`); and a link just closed: `[[Title]]`,
    /// `[[Title|shown]]` or `[text](url)` becomes the link the same
    /// Markdown would be (the phone's rule; the Mac has its `[[` popup).
    pub fn after_typing(&mut self) {
        if !self.typed_link() {
            self.core.after_typing();
        }
    }

    /// A link whose `]]` or `)` was just typed, made a link with the
    /// marks it was typed with, the caret after it. Not in code, not a
    /// picture (`![`), not over a link or code already there, not over a
    /// line break or past 200 characters, and only if the Markdown reader
    /// reads it as one link that saves (`checked_links`, and not one the
    /// save takes off: `new_link_refused`); else it stays as typed.
    fn typed_link(&mut self) -> bool {
        let Some(sel) = self.core.sel.filter(|s| s.is_collapsed()) else { return false };
        let b = &self.core.doc.blocks[0];
        if matches!(b.kind, BlockKind::Code { .. }) {
            return false;
        }
        let t = &b.text.text;
        let end = sel.caret.offset.min(t.len());
        let before = &t[..end];
        let start = if let Some(open) = before.strip_suffix("]]") {
            open.rfind("[[")
        } else if before.ends_with(')') {
            before.rfind("](").and_then(|mid| before[..mid].rfind('['))
        } else {
            None
        };
        let Some(start) = start else { return false };
        let src = &before[start..];
        if src.contains('\n') || src.chars().count() > 204 || t[..start].ends_with('!') || t[..start].ends_with('[') {
            return false;
        }
        if b.text.spans().any(|(r, m)| r.start < end && start < r.end && (m.code || m.link.is_some() || m.inline.is_some())) {
            return false;
        }
        let read = learning_skills_core::format::markdown::from_markdown(src);
        let [one] = read.as_slice() else { return false };
        let [run] = one.text.runs.as_slice() else { return false };
        let Some(link) = run.marks.link.clone() else { return false };
        // As the save would keep it (`checked_links`, and `save_check`'s
        // refusals: javascript:, a file: that isn't an attachment, …): a
        // link the save would take off stays as typed, visibly, never a
        // link in the field that's then saved as words.
        if crate::checked_links(&crate::runs_of(&one.text), &RichText::default()).is_err() || crate::new_link_refused(&self.assets, &link) {
            return false;
        }
        let mut marks = b.text.marks_at_run(start);
        marks.link = Some(link);
        let mut ins = RichText::default();
        ins.push(&one.text.text, marks);
        let caret = start + one.text.text.len();
        self.core.doc.blocks[0].text.replace(start..end, &ins);
        self.core.sel = Some(Sel::caret(Pos { block: self.id, offset: caret }));
        self.core.pending_marks = None;
        self.core.reset_coalesce();
        true
    }
}

impl Engine {
    /// Open block `block_id` for editing in memory. `NotEditable` where
    /// `block_runs` is.
    pub fn open_block_edit(&self, uid: String, block_id: u64) -> Result<BlockEdit, EngineError> {
        let base = self.block_runs(uid.clone(), block_id)?;
        let b = self.read_block(&uid, block_id, |b| b.clone())?;
        let id = b.id;
        let number = self.with(|s| {
            let doc = s.lib.get(s.id(&uid)?).ok_or(EngineError::NotFound)?;
            let mut blocks = doc.blocks.clone();
            as_numbered(&mut blocks, id);
            Ok(number_of(&blocks, id).unwrap_or(1))
        })?;
        let assets = self.with(|s| Ok(s.assets.clone()))?;
        Ok(BlockEdit::over(uid, b, base, assets, number))
    }

    /// Whether the stored block is still what `edit` was opened from or
    /// last saved (a sync hasn't changed its words, marks or kind since).
    /// The tick of a block opened as a to-do doesn't count: it's ticked
    /// beside the open field, and a save leaves it as stored. In one a
    /// marker made here it does: undoing the marker would be a clash with
    /// the tick, and the save would keep a second copy of the words.
    /// Asked before an undo, which otherwise could put words from before
    /// the other device's change back over it.
    pub fn block_edit_current(&self, edit: &BlockEdit) -> Result<bool, EngineError> {
        self.read_block(&edit.uid, edit.id.0, |b| {
            let ticked = edit.opened_todo && matches!(b.kind, BlockKind::Todo { .. });
            (b.kind == edit.base_kind || ticked) && crate::blocks::same_words(&crate::runs_of(&b.text), &edit.base)
        })
    }

    /// Save the open block: `set_block_runs` against the runs last saved,
    /// so a sync's edit made meanwhile is kept below it. The ids of the
    /// blocks it's now.
    /// A marker typed since the last save stores the block's new kind in
    /// the same change.
    pub fn save_block_edit(&self, edit: &mut BlockEdit) -> Result<Vec<u64>, EngineError> {
        let runs = edit.runs();
        let kind = edit.stored_kind();
        let new_kind = (kind != edit.base_kind).then(|| (edit.base_kind.clone(), kind.clone()));
        let ids = self.set_block_runs_and_kind(edit.uid.clone(), edit.id.0, runs.clone(), Some(edit.base.clone()), new_kind)?;
        edit.base = runs;
        edit.base_kind = kind;
        Ok(ids)
    }
}

/// Block `id` made a numbered item, wherever it is.
fn as_numbered(blocks: &mut [learning_skills_core::Block], id: BlockId) -> bool {
    blocks.iter_mut().any(|b| {
        if b.id == id {
            b.kind = BlockKind::Ordered;
            true
        } else {
            as_numbered(&mut b.children, id)
        }
    })
}

/// Block `id`'s number if it's a numbered item, by the note's numbering.
fn number_of(blocks: &[learning_skills_core::Block], id: BlockId) -> Option<u32> {
    let numbers = learning_skills_core::list::ordered_numbers(blocks);
    blocks.iter().zip(numbers).find_map(|(b, n)| if b.id == id { n.or(Some(1)) } else { number_of(&b.children, id) })
}

#[cfg(test)]
#[path = "typed_link_tests.rs"]
mod typed_link_tests;

#[cfg(test)]
#[path = "block_edit_undo_tests.rs"]
mod block_edit_undo_tests;

#[cfg(test)]
#[path = "set_link_tests.rs"]
mod set_link_tests;

#[cfg(test)]
#[path = "typed_marker_tests.rs"]
mod typed_marker_tests;
