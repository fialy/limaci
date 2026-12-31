//! Which recordings the AI has been shown, and as what.
//!
//! The AI writes a note back from what it read, which can be a while ago:
//! a recording that ran then, or wasn't there yet, may have ended since.
//! Its block then looks like any finished recording the AI leaves out. So
//! what each turn was shown is kept here, in memory only, and a recording
//! it was never shown finished isn't taken out by it.

use learning_skills_core::{Block, BlockKind, DocId};
use std::cell::RefCell;

/// What the AI is told when a recording it hasn't seen finished stays.
pub(crate) const KEPT_NEW_RECORDING: &str = "A recording in the note was added or finished after you read it, so its block was kept.";

/// The refusal when that recording itself would have to go.
pub(crate) const NEW_RECORDING_STAYS: &str = "That recording was added or finished after you read the note, so nothing was changed. Read the note again first.";

/// A recording as it was shown.
#[derive(Clone)]
struct Shown {
    block: u64,
    /// Its file (none while it ran) each time it was shown with another
    /// one, the last one last: the AI may write back any of them.
    srcs: Vec<String>,
    /// The last one was in the whole note, not a search hit alone.
    whole: bool,
}

/// The turn (`None`: a caller outside the app), the note, its recordings
/// in reading order.
type Read = (Option<u64>, DocId, Vec<Shown>);

/// So many notes read are remembered. One forgotten counts as not read:
/// its recordings stay until it's read again.
const MOST: usize = 256;

thread_local! {
    static READS: RefCell<Vec<Read>> = const { RefCell::new(Vec::new()) };
}

/// The recordings in `blocks`, added to what `was` shown.
fn recordings(blocks: &[Block], was: &[Shown], out: &mut Vec<Shown>) {
    for b in blocks {
        if let BlockKind::Audio { src, .. } = &b.kind {
            let mut srcs = was.iter().find(|s| s.block == b.id.0).map(|s| s.srcs.clone()).unwrap_or_default();
            srcs.retain(|s| s != src);
            srcs.push(src.clone());
            out.push(Shown { block: b.id.0, srcs, whole: true });
        }
        recordings(&b.children, was, out);
    }
}

/// This turn's recordings of note `id`, as last shown.
fn shown(id: DocId) -> Vec<Shown> {
    let turn = crate::ai_journal::applying_turn();
    READS.with_borrow(|r| r.iter().find(|(t, n, _)| (*t, *n) == (turn, id)).map(|r| r.2.clone()).unwrap_or_default())
}

fn remember(id: DocId, now: Vec<Shown>) {
    let turn = crate::ai_journal::applying_turn();
    READS.with_borrow_mut(|r| {
        r.retain(|(t, n, _)| (*t, *n) != (turn, id));
        if r.len() >= MOST {
            r.remove(0);
        }
        r.push((turn, id, now));
    });
}

/// The AI is shown note `id` whole.
pub(super) fn read(id: DocId, blocks: &[Block]) {
    let mut now = Vec::new();
    recordings(blocks, &shown(id), &mut now);
    remember(id, now);
}

/// The AI is shown one block of note `id`.
pub(super) fn read_one(id: DocId, b: &Block) {
    let BlockKind::Audio { src, .. } = &b.kind else { return };
    let mut now = shown(id);
    match now.iter_mut().find(|s| s.block == b.id.0) {
        Some(s) if s.srcs.last() == Some(src) => {}
        Some(s) => {
            s.srcs.push(src.clone());
            s.whole = false;
        }
        None => now.push(Shown { block: b.id.0, srcs: vec![src.clone()], whole: false }),
    }
    remember(id, now);
}

/// Whether `b` is a recording of note `id` that this turn wasn't shown
/// with the sound it has now. `whole`: a search hit doesn't count, as the
/// AI's text of the note is from a reading of the note.
pub(super) fn unseen(id: DocId, b: &Block, whole: bool) -> bool {
    let BlockKind::Audio { src, .. } = &b.kind else { return false };
    !shown(id).iter().any(|s| s.block == b.id.0 && s.srcs.last() == Some(src) && (s.whole || !whole))
}

/// Lines in `new`, the AI's text for note `id`, of recordings that have
/// other sound now than when they were shown (`note`: its blocks now):
/// those recordings as they are now. `only`: that one block's.
pub(super) fn as_now(id: DocId, note: &[Block], new: &mut [Block], only: Option<u64>) {
    fn lines(new: &[Block], out: &mut Vec<String>) {
        for b in new {
            if let BlockKind::Audio { src, .. } = &b.kind {
                out.push(src.clone());
            }
            lines(&b.children, out);
        }
    }
    fn swap(note: &[Block], new: &mut [Block], left: &mut Vec<Shown>, all: &[String]) {
        for b in new {
            if let BlockKind::Audio { src, .. } = &b.kind
                && let Some(i) = left
                    .iter()
                    .position(|s| s.srcs.last() == Some(src) && !all.contains(src))
                    .or_else(|| left.iter().position(|s| s.srcs.contains(src)))
            {
                let was = src.clone();
                let block = left.remove(i).block;
                if let Some(now) = super::find_block(note, block)
                    && matches!(&now.kind, BlockKind::Audio { src, .. } if !src.is_empty() && *src != was)
                {
                    *b = Block { depth: b.depth, children: std::mem::take(&mut b.children), ..now.clone() };
                }
            }
            swap(note, &mut b.children, left, all);
        }
    }
    let mut left = shown(id);
    left.retain(|s| only.is_none_or(|o| o == s.block));
    // One written as it is now isn't an older line's too.
    left.retain(|s| super::find_block(note, s.block).is_none_or(|b| b.kind.is_recording() || !super::has_line(new, b)));
    // Shown alike (all ran), with a line for each: in reading order. With
    // fewer lines, first those last shown so.
    let mut all = Vec::new();
    lines(new, &mut all);
    let count = all.clone();
    all.retain(|src| count.iter().filter(|s| *s == src).count() >= left.iter().filter(|s| s.srcs.contains(src)).count());
    swap(note, new, &mut left, &all);
}

/// `new` without lines of recordings that ran when they were read, in an
/// earlier turn, but for as many as still run in the note (`note`): the
/// others name nothing.
pub(super) fn without_old_lines(note: &[Block], new: &mut Vec<Block>) {
    fn running(bs: &[Block]) -> usize {
        bs.iter().map(|b| usize::from(b.kind.is_recording()) + running(&b.children)).sum()
    }
    fn out(new: &mut Vec<Block>, left: &mut usize) {
        new.retain_mut(|b| {
            if b.kind.is_recording() {
                if *left == 0 {
                    return false;
                }
                *left -= 1;
            }
            out(&mut b.children, left);
            true
        });
    }
    out(new, &mut running(note));
}
