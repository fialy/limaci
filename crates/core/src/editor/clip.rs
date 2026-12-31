//! What Copy and Cut take: the selected blocks as they are, for a paste in
//! this app, and readable words for any other. Kept in memory only.

use super::{Core, Pos, Sel};
use crate::{Block, BlockId, BlockKind, Document};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// The words, for other apps, and where blocks can't go (a table's
    /// cell).
    pub text: String,
    /// The blocks, when more than one was selected. A first one begun
    /// partway is a paragraph: it joins what it's pasted after.
    pub blocks: Vec<Block>,
    /// The last block ended partway: what it's pasted before joins it.
    pub open_end: bool,
}

/// A block whose own text shows nowhere, or that has none: a selection
/// takes it whole, and no words may join it.
pub(super) fn solid(k: &BlockKind) -> bool {
    k.is_atomic() || matches!(k, BlockKind::Table(_) | BlockKind::File { .. } | BlockKind::Columns)
}

/// Whether plain lines hold all of `blocks` but their looks.
pub(super) fn only_words(blocks: &[Block]) -> bool {
    blocks.iter().all(|b| !solid(&b.kind) && b.children.is_empty())
}

/// `blocks` as words, a line each: a table as its Markdown, a picture too,
/// a file or a recording by its name, and what's nested under its block. An
/// empty line on each side of a table: a line right under one reads as its
/// next row.
pub(super) fn words(blocks: &[Block]) -> String {
    fn walk(blocks: &[Block], out: &mut Vec<(String, bool)>) {
        for b in blocks {
            match &b.kind {
                BlockKind::Table(_) => {
                    let alone = Block { depth: 0, children: Vec::new(), ..b.clone() };
                    let md = crate::format::markdown::to_markdown(&Document { blocks: vec![alone], ..Default::default() });
                    out.push((md.trim_end().to_string(), true));
                }
                BlockKind::Image { .. } => out.push((super::block_source(b).unwrap_or_default(), false)),
                BlockKind::File { path, name } => out.push((if name.trim().is_empty() { path.clone() } else { name.clone() }, false)),
                // Only what's in it shows.
                BlockKind::Columns if !b.children.is_empty() => {}
                _ => out.push((b.text.text.clone(), false)),
            }
            walk(&b.children, out);
        }
    }
    let mut lines = Vec::new();
    walk(blocks, &mut lines);
    let mut out = String::new();
    let mut after_table = false;
    for (n, (line, table)) in lines.iter().enumerate() {
        if n > 0 {
            out.push('\n');
            if (*table || after_table) && !out.ends_with("\n\n") {
                out.push('\n');
            }
        }
        out.push_str(line);
        after_table = *table;
    }
    out
}

impl Core {
    /// The selection as Copy takes it. An end in a cell takes the table
    /// whole. What's nested in a block goes with the end of its own words.
    pub fn clip(&self, sel: Sel) -> Clip {
        let sel = self.over_tables(sel);
        let (start, end) = self.ordered(sel);
        if sel.is_collapsed() {
            return Clip::default();
        }
        let (Some(si), Some(ei)) = (self.block_index(start.block), self.block_index(end.block)) else {
            // In one cell.
            return Clip { text: self.selected_text(sel), ..Clip::default() };
        };
        if si == ei {
            return Clip { text: self.selected_text(sel), ..Clip::default() };
        }
        let mut open_end = false;
        let mut blocks = self.doc.blocks[si..=ei].to_vec();
        for (n, b) in blocks.iter_mut().enumerate() {
            if b.kind.is_recording() {
                // Its file will be another block's: only its name.
                *b = Block { text: b.text.clone(), depth: b.depth, ..Block::new(b.id, BlockKind::Text) };
                continue;
            }
            if solid(&b.kind) {
                continue;
            }
            let len = b.text.len();
            if n == 0 && start.offset > 0 {
                // What's nested in it stays in the note (`delete_clip`).
                b.text = b.text.slice(start.offset.min(len)..len);
                b.kind = BlockKind::Text;
                b.children.clear();
            } else if n == ei - si && end.offset < len {
                b.text = b.text.slice(0..end.offset);
                b.children.clear();
                open_end = true;
                if end.offset == 0 {
                    // Only the line break before it.
                    b.kind = BlockKind::Text;
                }
            }
        }
        Clip { text: words(&blocks), blocks, open_end }
    }

    /// Delete `sel` as [`Self::clip`] took it: nothing goes that isn't in
    /// it. The caret's place after. No checkpoint.
    pub(super) fn delete_clip(&mut self, sel: Sel) -> Pos {
        let sel = self.over_tables(sel);
        let (start, end) = self.ordered(sel);
        if start.block != end.block
            && start.offset == 0
            && let Some(i) = self.block_index(start.block)
        {
            self.doc.blocks[i].children.clear();
        }
        self.apply_delete_range(sel)
    }

    /// Cut: the selection deleted (one undo step), and what it was. `None`,
    /// and nothing deleted, when there's nothing for the clipboard.
    pub fn cut_clip(&mut self) -> Option<Clip> {
        let sel = self.sel.filter(|s| !s.is_collapsed())?;
        let clip = Some(self.clip(sel)).filter(|c| !c.text.is_empty())?;
        self.pending_marks = None;
        self.reset_coalesce();
        self.checkpoint();
        let at = self.delete_clip(sel);
        self.sel = Some(Sel::caret(at));
        Some(clip)
    }

    /// Whether `b` is a recording that isn't finished: without a file yet,
    /// or recorded into again.
    pub(super) fn unfinished(&self, b: &Block) -> bool {
        b.kind.is_recording() || (self.recording == Some(b.id) && matches!(b.kind, BlockKind::Audio { .. }))
    }

    pub(super) fn has_unfinished(&self, blocks: &[Block]) -> bool {
        blocks.iter().any(|b| self.unfinished(b) || self.has_unfinished(&b.children))
    }

    /// Whether the selection holds a recording that isn't finished.
    pub fn unfinished_recording_in(&self, sel: Sel) -> bool {
        let (start, end) = self.ordered(self.over_tables(sel));
        let (Some(si), Some(ei)) = (self.block_index(start.block), self.block_index(end.block)) else { return false };
        si != ei && self.has_unfinished(&self.doc.blocks[si..=ei])
    }

    /// Paste `clip` `n` times, one undo step: its blocks, new ones with ids
    /// of their own; its words into a cell, and into code when words are
    /// all it is.
    pub fn paste_clip(&mut self, clip: &Clip, n: usize) {
        if clip.blocks.is_empty() || self.caret_cell().is_some() {
            self.paste(&clip.text.repeat(n));
            return;
        }
        self.pending_marks = None;
        self.reset_coalesce();
        self.checkpoint();
        for _ in 0..n {
            self.paste_target();
            let Some(i) = self.sel.and_then(|s| self.block_index(s.caret.block)) else { return };
            if matches!(self.doc.blocks[i].kind, BlockKind::Code { .. }) && only_words(&clip.blocks) {
                self.insert_at_caret(&clip.text);
                continue;
            }
            // Nested as deep under the caret's block as under the first.
            let (from, to) = (i16::from(clip.blocks[0].depth), i16::from(self.doc.blocks[i].depth));
            let mut blocks = clip.blocks.clone();
            for b in &mut blocks {
                b.depth = (i16::from(b.depth) - from + to).clamp(0, 16) as u8;
                if let BlockKind::Table(t) = &mut b.kind {
                    // `ensure_cell_ids` gives each a new one.
                    t.rows.iter_mut().flatten().for_each(|c| c.id = BlockId(0));
                }
            }
            self.splice_blocks(blocks, clip.open_end);
        }
        self.reset_coalesce();
    }

    /// `sel` with an end that's in a table's cell on the table itself,
    /// unless it's all in that cell.
    fn over_tables(&self, sel: Sel) -> Sel {
        if sel.anchor.block == sel.caret.block {
            return sel;
        }
        let over = |p: Pos| self.cell_at(p.block).map_or(p, |c| Pos { block: self.doc.blocks[c.table].id, offset: 0 });
        Sel { anchor: over(sel.anchor), caret: over(sel.caret) }
    }
}

/// A clip of whole lines (Vim's `yy`), or one that ends with a line break,
/// is put on lines of its own.
pub(super) fn whole_lines(clip: &Clip) -> Option<Vec<Block>> {
    let mut blocks = clip.blocks.clone();
    if clip.open_end {
        let last = blocks.pop()?;
        if !last.text.is_empty() || blocks.is_empty() {
            return None;
        }
        return Some(blocks);
    }
    clip.text.ends_with('\n').then_some(blocks)
}
