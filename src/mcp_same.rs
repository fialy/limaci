//! A whole-note rewrite by the AI, matched with the blocks the note had.
//!
//! The AI is shown Markdown, and Markdown can't hold all of a block: a file
//! is written as a link, a table without its column widths and always with a
//! header row, a picture without its width, words without their underline.
//! Taken as it comes back, the note would lose all that where the AI changed
//! nothing. So each block is also read the way the AI's text is
//! (`seen`): a block that comes back like that is the block it was, whole.
//! What the AI left out or changed is left out or changed.

use learning_skills_core::block::random_block_id;
use learning_skills_core::{Block, BlockId, BlockKind, Table, TableCell};
use learning_skills_engine::{keep_ids, normalized};
use std::collections::HashSet;
use std::mem::discriminant;

/// Whether `a` and `b` are the same but for their ids and indent.
fn same(a: &Block, b: &Block) -> bool {
    let flat = |b: &Block| normalized(&[Block { depth: 0, ..b.clone() }]);
    flat(a) == flat(b)
}

/// Which old block each new one is, and the old ones found.
struct Matched<'a> {
    old: &'a [Block],
    is: Vec<Option<usize>>,
    done: Vec<bool>,
}

impl Matched<'_> {
    /// `new[n]` is `old[o]`: whole, or, changed, as the given kind with the
    /// rest the AI's.
    fn put(&mut self, new: &mut [Block], n: usize, o: usize, kind: Option<BlockKind>) {
        let was = &self.old[o];
        let b = &mut new[n];
        match kind {
            Some(kind) => {
                (b.id, b.folded, b.kind) = (was.id, was.folded, kind);
                b.anchor = b.anchor.take().or_else(|| was.anchor.clone());
            }
            None => *b = Block { depth: b.depth, ..was.clone() },
        }
        self.is[n] = Some(o);
        self.done[o] = true;
    }
}

/// The blocks of `new` that are blocks of `old` get their ids, as
/// `keep_ids` gives them, and what Markdown couldn't hold of them. `read`:
/// a block as the AI's text would be read, had the AI left it as it was.
pub(super) fn keep(old: &[Block], new: &mut [Block], read: impl Fn(&Block) -> Vec<Block>) {
    let seen: Vec<Block> = old
        .iter()
        .map(|o| match <[Block; 1]>::try_from(read(o)) {
            Ok([s]) => Block { id: o.id, folded: o.folded, depth: o.depth, ..s },
            // Not one block to the AI: only itself is like it.
            Err(_) => o.clone(),
        })
        .collect();
    keep_ids(&seen, new);
    let mut m = Matched { old, is: vec![None; new.len()], done: vec![false; old.len()] };
    // As they were, first where they were...
    for n in 0..new.len() {
        if let Some(o) = old.iter().position(|b| b.id == new[n].id).filter(|&o| !m.done[o] && same(&new[n], &seen[o])) {
            m.put(new, n, o, None);
        }
    }
    // ...then anywhere, those that Markdown changes, and recordings: one
    // moved is the same one.
    for (o, (was, seen)) in old.iter().zip(&seen).enumerate() {
        if !m.done[o]
            && (!same(was, seen) || matches!(was.kind, BlockKind::Audio { .. }))
            && let Some(n) = (0..new.len()).find(|&n| m.is[n].is_none() && same(&new[n], seen))
        {
            m.put(new, n, o, None);
        }
    }
    // A file under another name.
    for (o, was) in old.iter().enumerate() {
        let BlockKind::File { path, .. } = &was.kind else { continue };
        if !m.done[o]
            && let Some((n, name)) = (0..new.len()).filter(|&n| m.is[n].is_none()).find_map(|n| Some((n, file_name(&new[n], path)?)))
        {
            new[n].text = Default::default();
            m.put(new, n, o, Some(BlockKind::File { path: path.clone(), name }));
        }
    }
    // A table with other cells: the one most like it, else the one in its
    // place if it's as big.
    let table = |b: &Block| if let BlockKind::Table(t) = &b.kind { Some(t.clone()) } else { None };
    loop {
        let mut best: Option<(usize, usize, usize)> = None;
        for (o, was) in old.iter().enumerate().filter(|(o, _)| !m.done[*o]).filter_map(|(o, b)| Some((o, table(b)?))) {
            for (n, now) in new.iter().enumerate().filter(|(n, _)| m.is[*n].is_none()).filter_map(|(n, b)| Some((n, table(b)?))) {
                let (alike, all) = cells_alike(&was, &now);
                let placed = new[n].id == old[o].id && was.cols() == now.cols() && was.rows.len() == now.rows.len();
                let score = if alike > 0 && alike * 3 >= all { alike + 1 } else { usize::from(placed) };
                if score > best.map_or(0, |b| b.0) {
                    best = Some((score, o, n));
                }
            }
        }
        let Some((_, o, n)) = best else { break };
        let (Some(was), Some(now)) = (table(&old[o]), table(&new[n])) else { break };
        m.put(new, n, o, Some(BlockKind::Table(looks_kept(&was, now))));
    }
    // An id given for a place only: not to another kind of block, nor one
    // whose own block is elsewhere.
    let mut used: HashSet<u64> = old.iter().map(|b| b.id.0).collect();
    used.extend(new.iter().map(|b| b.id.0));
    for (b, is) in new.iter_mut().zip(&m.is) {
        if is.is_none()
            && let Some(o) = old.iter().position(|o| o.id == b.id)
            && (m.done[o] || discriminant(&old[o].kind) != discriminant(&b.kind))
        {
            b.id = BlockId(std::iter::repeat_with(random_block_id).find(|id| used.insert(*id)).unwrap_or_default());
            if let BlockKind::Table(t) = &mut b.kind {
                t.rows.iter_mut().flatten().for_each(|c| c.id = BlockId::default());
            }
        }
    }
}

/// Empty lines, and the indent of what's outside a list: Markdown has
/// neither, so the AI never saw them. Back wherever it left the text around
/// them, once `keep` has said which blocks are which. Where that isn't
/// clear, its text is followed. `empty`: which of `old` read as nothing.
pub(super) fn spacing(old: &[Block], empty: &[bool], new: &mut Vec<Block>) {
    let still = |b: &Block| old.iter().position(|o| o.id == b.id).filter(|&o| clearly(&old[o], b));
    // The old blocks the AI saw on each side of a place: side by side in
    // `old` too, what was between them is only empty lines.
    let shown: Vec<usize> = (0..old.len()).filter(|&o| !empty[o]).collect();
    let is: Vec<Option<usize>> = new.iter().map(still).collect();
    let nth = |o: usize| shown.iter().position(|&s| s == o);
    let mut out: Vec<Block> = Vec::with_capacity(new.len());
    let mut from = Some(0);
    for (b, o) in new.drain(..).zip(&is) {
        if let (Some(a), Some(o)) = (from, *o)
            && nth(o) == Some(a)
        {
            out.extend(old[if a == 0 { 0 } else { shown[a - 1] + 1 }..o].iter().cloned());
        }
        from = o.and_then(nth).map(|n| n + 1);
        out.push(b);
    }
    if from == Some(shown.len()) {
        out.extend(old[shown.last().map_or(0, |l| l + 1)..].iter().cloned());
    }
    *new = out;
    // An indent outside a list, unless it would now be a list's.
    let (read, mut lists, now) = (read_depths(old), Vec::new(), &mut *new);
    for b in now {
        if b.depth == 0
            && !is_list(&b.kind)
            && let Some(o) = old.iter().position(|o| o.id == b.id).filter(|&o| read[o] == 0 && clearly(&old[o], b))
            && in_list(&lists, old[o].depth).is_none()
        {
            b.depth = old[o].depth;
        }
        step(&mut lists, b);
    }
}

fn is_list(k: &BlockKind) -> bool {
    matches!(k, BlockKind::Bullet | BlockKind::Ordered | BlockKind::Todo { .. })
}

/// The open list item a block at `depth` is under, as Markdown is written
/// (`write_blocks`): one level above it. `lists`: the open items' depths.
fn in_list(lists: &[u8], depth: u8) -> Option<u8> {
    lists.iter().rev().copied().find(|&d| d < depth).filter(|d| d + 1 >= depth)
}

/// `lists` after block `b`, and the depth it has once written and read:
/// how many open items it's under.
fn step(lists: &mut Vec<u8>, b: &Block) -> u8 {
    lists.retain(|&d| d < b.depth);
    if !is_list(&b.kind) && in_list(lists, b.depth).is_none() {
        lists.clear();
    }
    let read = lists.len() as u8;
    if is_list(&b.kind) {
        lists.push(b.depth);
    }
    read
}

/// The depths `blocks` have once written as Markdown and read again: an
/// indent that isn't under a list's item is gone.
pub(super) fn read_depths(blocks: &[Block]) -> Vec<u8> {
    let mut lists = Vec::new();
    blocks.iter().map(|b| step(&mut lists, b)).collect()
}

/// Whether `b` is clearly `was`, which its id says already: the same, or
/// of its kind with at least half the words the same.
fn clearly(was: &Block, b: &Block) -> bool {
    fn all(b: &Block) -> Vec<String> {
        let text = match &b.kind {
            BlockKind::Table(t) => t.rows.iter().flatten().map(words).collect::<Vec<_>>().join(" "),
            BlockKind::File { path, .. } => path.clone(),
            BlockKind::Image { src, .. } | BlockKind::Audio { src, .. } => src.clone(),
            // A quote's lines under it are read as its own.
            _ => std::iter::once(b).chain(&b.children).map(|b| b.text.text.as_str()).collect::<Vec<_>>().join(" "),
        };
        text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect()
    }
    if same(was, b) {
        return true;
    }
    let (from, mut to) = (all(was), all(b));
    let most = from.len().max(to.len());
    let alike = from.iter().filter(|w| to.iter().position(|t| t == *w).map(|i| to.swap_remove(i)).is_some()).count();
    discriminant(&was.kind) == discriminant(&b.kind) && alike > 0 && alike * 2 >= most
}

/// The name in `b`, if it's only a link to the file `path`. A path with
/// spaces is no link to Markdown: its text is then what was written.
fn file_name(b: &Block, path: &str) -> Option<String> {
    if b.kind != BlockKind::Text || path.is_empty() {
        return None;
    }
    let t = b.text.text.trim();
    let linked = !t.is_empty() && b.text.spans().all(|(r, m)| m.link.as_deref() == Some(path) || b.text.text[r].trim().is_empty());
    if linked {
        return Some(t.to_string());
    }
    t.strip_prefix('[')?.strip_suffix(')')?.strip_suffix(path)?.strip_suffix("](").filter(|n| !n.contains('\n')).map(str::to_string)
}

fn words(c: &TableCell) -> &str {
    c.text.text.trim()
}

/// How many of `was`'s cells with words `now` has too, of how many.
fn cells_alike(was: &Table, now: &Table) -> (usize, usize) {
    let mut left: Vec<&str> = now.rows.iter().flatten().map(words).collect();
    let cells: Vec<&str> = was.rows.iter().flatten().map(words).filter(|w| !w.is_empty()).collect();
    let alike = cells.iter().filter(|w| left.iter().position(|l| l == *w).map(|i| left.swap_remove(i)).is_some()).count();
    (alike, cells.len())
}

/// `now`, the AI's, with `was`'s header setting and column widths.
fn looks_kept(was: &Table, mut now: Table) -> Table {
    let top = |t: &Table, r: usize| t.rows.get(r).map(|r| r.iter().map(|c| words(c).to_string()).collect::<Vec<_>>());
    // A new row put above the first one, in a table without a header, is one.
    let first = top(was, 0).filter(|r| r.iter().any(|w| !w.is_empty()));
    let above = now.rows.len() > was.rows.len() && !(0..was.rows.len()).any(|r| top(was, r) == top(&now, 0));
    now.header = was.header || (first.is_some() && above && (1..now.rows.len()).any(|r| top(&now, r) == first));
    // Its cells are its own, not those of the table that was in its place.
    for (r, row) in now.rows.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            cell.id = was.rows.get(r).and_then(|r| r.get(c)).map_or_else(BlockId::default, |c| c.id);
        }
    }
    if let Some(widths) = was.widths.as_ref().filter(|w| !w.is_empty() && w.len() == was.cols()) {
        // Each column by its first cell, else by its place.
        let (from, to) = (top(was, 0).unwrap_or_default(), top(&now, 0).unwrap_or_default());
        let mut free = vec![true; widths.len()];
        let mut at: Vec<Option<usize>> = to
            .iter()
            .map(|t| {
                let c = from.iter().enumerate().position(|(c, f)| free[c] && !t.is_empty() && f == t)?;
                free[c] = false;
                Some(c)
            })
            .collect();
        if now.cols() == widths.len() {
            for (c, a) in at.iter_mut().enumerate() {
                if a.is_none() && free[c] {
                    free[c] = false;
                    *a = Some(c);
                }
            }
        }
        let even = widths.iter().sum::<f32>() / widths.len() as f32;
        now.widths = Some(at.into_iter().map(|c| c.map_or(even, |c| widths[c])).collect());
    }
    now
}
