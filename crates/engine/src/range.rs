//! Text selected across blocks (the iPhone's Select Text): copy, delete
//! and marks from a place in one block to a place in another.
//!
//! What a range does is core's (`Core::selected_text`, `selected_blocks`,
//! `delete_selection`, `toggle_mark`, as on the Mac); here is what's
//! checked first, and how the phone's flat list of blocks reaches it.
//!
//! Places count UTF-16 units, UIKit's. A block without words of its own
//! (a picture, divider, recording, table, file, columns) is one unit: 0
//! is before it, 1 after it.
//!
//! Every call takes `seen`: the blocks the range covers as they were when
//! the text was shown (`note_for_selecting` reads both at once). If any
//! changed since, by a sync or anyone, nothing is done and the call says
//! which: a place is never used on a text it wasn't made for.

use crate::blocks::{SeenBlock, block_at, delete_one, find, fingerprint, list_of, markdown_of, not_editable, own_markdown};
use crate::{BlockView, Engine, EngineError, Mark, Run, runs_of, view_blocks};
use learning_skills_core::{Block, BlockKind, Core, Document, Pos, RichText, Sel};
use std::sync::atomic::Ordering;

/// A place in a note's text: before UTF-16 unit `offset` of block `block`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPlace {
    pub block: u64,
    pub offset: u32,
}

/// A note's blocks as shown, and what each was at that moment.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectableNote {
    pub blocks: Vec<BlockView>,
    pub seen: Vec<SeenBlock>,
}

/// A range copied: the Mac's plain text, Markdown, and the runs of each
/// block's part. All empty when `changed` isn't.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RangeCopy {
    pub text: String,
    pub markdown: String,
    pub runs: Vec<Vec<Run>>,
    pub changed: Vec<u64>,
}

/// The note's blocks as deleting a range would leave them; nothing is
/// saved. Empty when `changed` isn't.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RangePreview {
    pub blocks: Vec<BlockView>,
    pub changed: Vec<u64>,
}

/// A block selected whole or not at all: no words of its own to be in.
fn solid(k: &BlockKind) -> bool {
    matches!(
        k,
        BlockKind::Image { .. } | BlockKind::Divider | BlockKind::Audio { .. } | BlockKind::Table(_) | BlockKind::File { .. } | BlockKind::Columns
    )
}

/// Where every block is, in the order shown (children after their parent).
fn flat(blocks: &[Block]) -> Vec<Vec<usize>> {
    fn walk(bs: &[Block], at: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (i, b) in bs.iter().enumerate() {
            at.push(i);
            out.push(at.clone());
            walk(&b.children, at, out);
            at.pop();
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut Vec::new(), &mut out);
    out
}

fn bad_place(why: &str) -> EngineError {
    EngineError::Other { message: format!("not a place in the text: {why}") }
}

/// The byte offset of `u` in `s`: exactly there, or refused.
fn exact_byte(s: &str, u: u32) -> Result<usize, EngineError> {
    let mut n = 0u32;
    for (i, c) in s.char_indices() {
        if n == u {
            return Ok(i);
        }
        n += c.len_utf16() as u32;
        if n > u {
            return Err(bad_place("inside a character"));
        }
    }
    if n == u { Ok(s.len()) } else { Err(bad_place("past the end")) }
}

/// One end, checked: its row, and its offset in bytes (0 or 1 in a solid
/// block).
type End = (usize, usize);

/// What a range covers, checked.
enum Covered {
    /// These changed since they were seen.
    Changed(Vec<u64>),
    /// Nothing (both ends at one place, or on a solid block's one side).
    Nothing,
    Range(End, End),
}

/// Check a range against the note as it is now. `rows`: the note's blocks
/// in the order shown.
fn covered(rows: &[&Block], start: TextPlace, end: TextPlace, seen: &[SeenBlock]) -> Result<Covered, EngineError> {
    let row = |id: u64| rows.iter().position(|b| b.id.0 == id);
    // An end that was seen and has gone since is a change; one never seen
    // isn't a block of this note.
    let (si, ei) = match (row(start.block), row(end.block)) {
        (Some(s), Some(e)) => (s, e),
        (s, e) => {
            let gone: Vec<u64> = [(s, start.block), (e, end.block)].iter().filter(|(r, _)| r.is_none()).map(|(_, id)| *id).collect();
            if gone.iter().any(|id| !seen.iter().any(|x| x.id == *id)) {
                return Err(EngineError::NotFound);
            }
            return Ok(Covered::Changed(gone));
        }
    };
    if si > ei {
        // The ends swapped places in a sync, or were never in order.
        let was = |id: u64| seen.iter().position(|x| x.id == id);
        return match (was(start.block), was(end.block)) {
            (Some(a), Some(b)) if a < b => Ok(Covered::Changed(vec![start.block, end.block])),
            _ => Err(bad_place("the start is after the end")),
        };
    }
    // The blocks covered now are exactly those seen, each as it was: one
    // edited, added among them, moved or gone is a change.
    let now: Vec<SeenBlock> = rows[si..=ei].iter().map(|b| SeenBlock { id: b.id.0, fingerprint: fingerprint(b) }).collect();
    if now != seen {
        let mut changed: Vec<u64> = now.iter().filter(|n| !seen.contains(n)).map(|n| n.id).collect();
        changed.extend(seen.iter().map(|s| s.id).filter(|id| !now.iter().any(|n| n.id == *id)));
        if changed.is_empty() {
            // The same blocks in another order.
            changed = now.iter().map(|n| n.id).collect();
        }
        return Ok(Covered::Changed(changed));
    }
    let place = |i: usize, u: u32| -> Result<usize, EngineError> {
        if solid(&rows[i].kind) {
            return if u <= 1 { Ok(u as usize) } else { Err(bad_place("past the end")) };
        }
        exact_byte(&rows[i].text.text, u)
    };
    let (mut s, mut e) = ((si, place(si, start.offset)?), (ei, place(ei, end.offset)?));
    if s > e {
        return Err(bad_place("the start is after the end"));
    }
    // An end on the far side of a solid block leaves it out.
    if solid(&rows[s.0].kind) && s.1 == 1 && s.0 < e.0 {
        s = (s.0 + 1, 0);
    }
    if solid(&rows[e.0].kind) && e.1 == 0 && s.0 < e.0 {
        let i = e.0 - 1;
        e = (i, if solid(&rows[i].kind) { 1 } else { rows[i].text.text.len() });
    }
    Ok(if s >= e { Covered::Nothing } else { Covered::Range(s, e) })
}

/// The range as core's selection. A solid block at an end is in, whole.
fn sel(rows: &[&Block], s: End, e: End) -> Sel {
    let at = |(i, o): End, end: bool| {
        let b = rows[i];
        let offset = match (solid(&b.kind), end) {
            (true, false) => 0,
            (true, true) => b.text.text.len(),
            _ => o,
        };
        Pos { block: b.id, offset }
    };
    Sel { anchor: at(s, false), caret: at(e, true) }
}

/// A table's or file's part is empty in core's plain text: its Markdown
/// instead, or its words would be gone once Cut and pasted as text.
fn with_words(b: &Block, part: RichText) -> RichText {
    if part.text.is_empty() && solid(&b.kind) && !matches!(b.kind, BlockKind::Divider) { RichText::plain(own_markdown(b)) } else { part }
}

/// The note as the phone shows it: every block a row of its own, none
/// inside another.
fn rows_as_note(rows: &[&Block]) -> Core {
    let blocks = rows.iter().map(|b| Block { children: Vec::new(), ..(*b).clone() }).collect();
    Core::new(Document { blocks, ..Document::default() })
}

/// Delete the range from `blocks`. The blocks that changed since they were
/// seen; if any, nothing was deleted.
fn cut(blocks: &mut Vec<Block>, start: TextPlace, end: TextPlace, seen: &[SeenBlock]) -> Result<Vec<u64>, EngineError> {
    let paths = flat(blocks);
    let rows: Vec<&Block> = paths.iter().map(|p| block_at(blocks, p)).collect();
    let (s, e) = match covered(&rows, start, end, seen)? {
        Covered::Changed(ids) => return Ok(ids),
        Covered::Nothing => return Ok(Vec::new()),
        Covered::Range(s, e) => (s, e),
    };
    // A solid block alone: as Delete on it.
    if s.0 == e.0 && solid(&rows[s.0].kind) {
        // Columns would take what's in them, which isn't selected.
        if !rows[s.0].children.is_empty() {
            return Err(not_editable());
        }
        let id = rows[s.0].id.0;
        delete_one(blocks, id)?;
        return Ok(Vec::new());
    }
    let sel = sel(&rows, s, e);
    let (sp, ep) = (paths[s.0].clone(), paths[e.0].clone());
    // Core's delete works on one list of blocks, and takes an end block's
    // children along with it: refused where they'd go unselected.
    let siblings = sp.len() == ep.len() && sp[..sp.len() - 1] == ep[..ep.len() - 1];
    if s.0 != e.0 && (!siblings || !rows[e.0].children.is_empty()) {
        return Err(not_editable());
    }
    let (list, i) = list_of(blocks, &sp);
    let j = *ep.last().expect("a path");
    let mut part: Vec<Block> = list[i..=j].to_vec();
    if i != j {
        // The first block's children are all in the range (they show
        // before the next block).
        part[0].children.clear();
        // Core takes a divider at an end whole, and would join text to a
        // table or a file: any solid end goes as a divider does.
        for k in [0, j - i] {
            if solid(&part[k].kind) {
                part[k].kind = BlockKind::Divider;
            }
        }
    }
    let mut core = Core::new(Document { blocks: part, ..Document::default() });
    core.set_sel(sel);
    core.delete_selection();
    list.splice(i..=j, core.doc.blocks);
    if i != j {
        fit_depths(list, i);
    }
    Ok(Vec::new())
}

/// `cut`, with the recordings that ended since they were seen running (one
/// is stopped while the delete waits for its Undo) left in the note: only
/// the text around them goes. One the range starts or ends on, or that was
/// moved out of it, is a change, as any other.
fn cut_text(blocks: &mut Vec<Block>, start: TextPlace, end: TextPlace, seen: &[SeenBlock]) -> Result<Vec<u64>, EngineError> {
    let (Some(first), Some(last)) = (find(blocks, start.block).map(|p| p[0]), find(blocks, end.block).map(|p| p[0])) else {
        return cut(blocks, start, end, seen);
    };
    let ended = |i: usize, b: &Block| {
        first < i && i < last && matches!(b.kind, BlockKind::Audio { .. }) && !b.kind.is_recording() && {
            let ran = Block { kind: BlockKind::Audio { src: String::new(), duration_s: 0. }, text: RichText::default(), ..b.clone() };
            seen.iter().any(|s| s.id == b.id.0 && s.fingerprint == fingerprint(&ran))
        }
    };
    let (mut takes, mut rest) = (Vec::new(), Vec::new());
    for (i, b) in blocks.iter().enumerate() {
        if ended(i, b) { takes.push(b.clone()) } else { rest.push(b.clone()) }
    }
    let Some(depth) = takes.iter().map(|b| b.depth).min() else {
        return cut(blocks, start, end, seen);
    };
    let seen: Vec<SeenBlock> = seen.iter().filter(|s| takes.iter().all(|t| t.id.0 != s.id)).cloned().collect();
    let before = rest.clone();
    let changed = cut(&mut rest, start, end, &seen)?;
    if changed.is_empty() && rest != before {
        // After what's left of the first block, or in its place; past the
        // rows under it, which would be under the recording.
        let mut at = if rest.get(first).is_some_and(|b| b.id == before[first].id) { first + 1 } else { first };
        while rest.get(at).is_some_and(|b| b.depth > depth) {
            at += 1;
        }
        rest.splice(at..at, takes);
        fit_depths(&mut rest, at);
        *blocks = rest;
    }
    Ok(changed)
}

/// From `i` on, each row at most one deeper than the row it's under, so
/// the list is still Markdown after rows above went. Rows under the same
/// row stay beside each other. Only lowers depths.
fn fit_depths(list: &mut [Block], i: usize) {
    // The rows the next one may be under: each one's depth before and now.
    let mut above: Vec<(u8, u8)> = Vec::new();
    for (j, b) in list.iter_mut().enumerate() {
        let was = b.depth;
        while above.last().is_some_and(|&(w, _)| w >= was) {
            above.pop();
        }
        if j >= i {
            b.depth = above.last().map_or(0, |&(_, now)| was.min(now + 1));
        }
        above.push((was, b.depth));
    }
}

impl Engine {
    /// Note `uid`'s blocks as shown, and each one's fingerprint, read at
    /// one moment: what a selection's places are made on.
    pub fn note_for_selecting(&self, uid: String) -> Result<SelectableNote, EngineError> {
        self.with(|s| {
            let doc = s.lib.get(s.id(&uid)?).ok_or(EngineError::NotFound)?;
            let seen = flat(&doc.blocks)
                .iter()
                .map(|p| {
                    let b = block_at(&doc.blocks, p);
                    SeenBlock { id: b.id.0, fingerprint: fingerprint(b) }
                })
                .collect();
            Ok(SelectableNote { blocks: view_blocks(&doc.blocks, &s.assets, self.off_wifi.load(Ordering::Relaxed)), seen })
        })
    }

    /// What Copy puts on the clipboard for the range. `seen`: the blocks
    /// it covers, first to last, from `note_for_selecting`.
    pub fn copy_range(&self, uid: String, start: TextPlace, end: TextPlace, seen: Vec<SeenBlock>) -> Result<RangeCopy, EngineError> {
        self.with(|s| {
            let doc = s.lib.get(s.id(&uid)?).ok_or(EngineError::NotFound)?;
            let paths = flat(&doc.blocks);
            let rows: Vec<&Block> = paths.iter().map(|p| block_at(&doc.blocks, p)).collect();
            let (s, e) = match covered(&rows, start, end, &seen)? {
                Covered::Changed(changed) => return Ok(RangeCopy { changed, ..Default::default() }),
                Covered::Nothing => return Ok(RangeCopy::default()),
                Covered::Range(s, e) => (s, e),
            };
            if s.0 == e.0 && solid(&rows[s.0].kind) {
                let b = Block { children: Vec::new(), ..rows[s.0].clone() };
                let part = with_words(&b, if matches!(b.kind, BlockKind::Image { .. }) { RichText::plain(own_markdown(&b)) } else { b.text.clone() });
                return Ok(RangeCopy { text: part.text.clone(), runs: vec![runs_of(&part)], markdown: markdown_of(vec![b]), changed: Vec::new() });
            }
            let core = rows_as_note(&rows);
            let sel = sel(&rows, s, e);
            // One part for each row in the range.
            let parts: Vec<RichText> = core.selected_parts(sel).into_iter().zip(&rows[s.0..=e.0]).map(|(t, b)| with_words(b, t)).collect();
            Ok(RangeCopy {
                text: parts.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join("\n"),
                runs: parts.iter().map(runs_of).collect(),
                markdown: markdown_of(core.selected_blocks(sel)),
                changed: Vec::new(),
            })
        })
    }

    /// The note as `delete_range` would leave it, for the phone to show
    /// while Undo waits. Nothing is saved.
    pub fn preview_delete_range(&self, uid: String, start: TextPlace, end: TextPlace, seen: Vec<SeenBlock>) -> Result<RangePreview, EngineError> {
        self.with(|s| {
            let mut blocks = s.lib.get(s.id(&uid)?).ok_or(EngineError::NotFound)?.blocks.clone();
            let changed = cut_text(&mut blocks, start, end, &seen)?;
            if !changed.is_empty() {
                return Ok(RangePreview { changed, ..Default::default() });
            }
            Ok(RangePreview { blocks: view_blocks(&blocks, &s.assets, self.off_wifi.load(Ordering::Relaxed)), changed })
        })
    }

    /// Delete the range, as the Mac's Delete on a selection: what's left
    /// of the last block joins the first, a solid block at an end goes
    /// whole. One change. The blocks changed since they were `seen`: if
    /// there are any, nothing is deleted, so an edit never loses to it.
    /// Only a recording that ended since is no change: it stays.
    pub fn delete_range(&self, uid: String, start: TextPlace, end: TextPlace, seen: Vec<SeenBlock>) -> Result<Vec<u64>, EngineError> {
        self.edit_blocks(&uid, |_, blocks| cut_text(blocks, start, end, &seen))
    }

    /// `mark` on the range, or off if all of it has it, as the Mac's ⌘B on
    /// a selection: not in code, nor on solid blocks. One change. The
    /// blocks changed since they were `seen`: if any, nothing is marked.
    pub fn toggle_mark_range(&self, uid: String, start: TextPlace, end: TextPlace, mark: Mark, seen: Vec<SeenBlock>) -> Result<Vec<u64>, EngineError> {
        self.edit_blocks(&uid, |_, blocks| {
            let paths = flat(blocks);
            let (core, touched) = {
                let rows: Vec<&Block> = paths.iter().map(|p| block_at(blocks, p)).collect();
                let (s, e) = match covered(&rows, start, end, &seen)? {
                    Covered::Changed(ids) => return Ok(ids),
                    Covered::Nothing => return Ok(Vec::new()),
                    Covered::Range(s, e) => (s, e),
                };
                let mut core = rows_as_note(&rows);
                core.set_sel(sel(&rows, s, e));
                core.toggle_mark(mark.get(), mark.set());
                (core, s.0..=e.0)
            };
            // Only the texts come back: every block keeps its place, id
            // and children.
            for i in touched {
                let (list, at) = list_of(blocks, &paths[i]);
                list[at].text = core.doc.blocks[i].text.clone();
            }
            Ok(Vec::new())
        })
    }
}
