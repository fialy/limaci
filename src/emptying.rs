//! An AI's edit that leaves a note empty, or takes out most of it, asks
//! first, as a delete does: words hidden in a note could tell an AI to
//! wipe the others. Every AI's edits come through here (`mcp::
//! apply_checked`, and `run_command` in `mcp_bridge`).
//!
//! Measured against the note as it was when the answer began to change
//! it, so many small steps in one answer ask as one big one does. What
//! the AI wrote itself in that answer isn't counted, so a note it made
//! can be written again freely.

use learning_skills_core::{Block, BlockKind, DocId, Library, format::markdown};
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// It asks when less than one part in this many of the note would be left.
pub(crate) const LEFT: usize = 4;

/// A picture, a file or a recording counts as this many characters.
const PIECE: usize = 40;

/// Calls that are no turn's (another program's, over MCP) are one answer
/// until nothing has come for this long.
const IDLE: Duration = Duration::from_secs(600);

struct Seen {
    turn: Option<u64>,
    note: DocId,
    /// What there was when the answer began, with what a person or
    /// another device has added since.
    began: usize,
    /// What the answer's last change left.
    left: usize,
    at: Instant,
}

thread_local! {
    static SEEN: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
}

fn letters(s: &str) -> usize {
    crate::web_pages::visible(s).chars().filter(|c| !c.is_whitespace()).count()
}

/// Block `b` without what's under it: the characters that can be seen.
fn own(b: &Block) -> usize {
    letters(&b.text.text)
        + match &b.kind {
            BlockKind::Table(t) => t.rows.iter().flatten().map(|c| letters(&c.text.text)).sum(),
            BlockKind::Image { .. } | BlockKind::File { .. } | BlockKind::Audio { .. } => PIECE,
            _ => 0,
        }
}

pub(crate) fn size(blocks: &[Block]) -> usize {
    blocks.iter().map(|b| own(b) + size(&b.children)).sum()
}

/// The pictures, files and recordings in `blocks`, each as often as it's
/// there.
fn pieces(blocks: &[Block], out: &mut Vec<String>) {
    for b in blocks {
        out.extend(piece(b).map(str::to_string));
        pieces(&b.children, out);
    }
}

fn piece(b: &Block) -> Option<&str> {
    match &b.kind {
        BlockKind::Image { src, .. } | BlockKind::File { path: src, .. } | BlockKind::Audio { src, .. } => Some(src),
        _ => None,
    }
}

/// `size` of what an AI writes in the place of blocks that held `had`: a
/// picture counts as one only as often as it was there, so rows of made-up
/// ones don't stand in for a note's words.
fn kept(blocks: &[Block], had: &mut Vec<String>) -> usize {
    let one = |b: &Block, had: &mut Vec<String>| match piece(b) {
        Some(src) => match had.iter().position(|h| h == src) {
            Some(i) => {
                had.swap_remove(i);
                own(b)
            }
            None => own(b) - PIECE,
        },
        None => own(b),
    };
    blocks.iter().map(|b| one(b, had) + kept(&b.children, had)).sum()
}

/// `kept`, for the whole of `note` written anew as `blocks`.
pub(crate) fn kept_of(lib: &Library, note: DocId, blocks: &[Block]) -> usize {
    let mut had = Vec::new();
    lib.get(note).iter().for_each(|d| pieces(&d.blocks, &mut had));
    kept(blocks, &mut had)
}

fn of(lib: &Library, note: DocId) -> usize {
    lib.get(note).map_or(0, |d| size(&d.blocks))
}

fn with<T>(note: DocId, now: usize, f: impl FnOnce(&mut Seen) -> T) -> T {
    let turn = crate::ai_journal::applying_turn();
    SEEN.with_borrow_mut(|s| {
        s.retain(|s| s.turn.is_some() || s.at.elapsed() < IDLE);
        let i = s.iter().position(|s| (s.turn, s.note) == (turn, note)).unwrap_or_else(|| {
            s.push(Seen { turn, note, began: now, left: now, at: Instant::now() });
            s.len() - 1
        });
        let s = &mut s[i];
        // More than the answer left there: someone else wrote it.
        s.began += now.saturating_sub(s.left);
        s.left = now;
        s.at = Instant::now();
        f(s)
    })
}

/// The question for a change that would leave `after` in `note`, if it
/// needs one.
pub(crate) fn question(lib: &Library, note: DocId, after: usize) -> Option<String> {
    let now = of(lib, note);
    let began = with(note, now, |s| s.began);
    // It takes something out, and too little is left of what there was.
    if after >= now || after * LEFT >= began {
        return None;
    }
    let title = learning_skills_core::links::shown_title(&lib.get(note)?.title.text);
    Some(if after == 0 { format!("Let the assistant empty \u{201C}{title}\u{201D}?") } else { format!("Let the assistant take out most of \u{201C}{title}\u{201D}?") })
}

/// How much `write_note` or `replace_block` would leave in `note`; `None`
/// for a call that only adds, or that fails anyway.
pub(crate) fn after(lib: &Library, note: DocId, tool: &str, block: Option<u64>, md: &str) -> Option<usize> {
    let doc = lib.get(note)?;
    let mut blocks = markdown::from_markdown(md);
    // The note's title again, as a heading, isn't kept.
    crate::mcp::without_title(&mut blocks, &doc.title.text);
    match tool {
        "write_note" if !markdown::leaves_blocks_out(&doc.blocks) => Some(kept_of(lib, note, &blocks)),
        // What's under a replaced block stays.
        "replace_block" => {
            let old = crate::mcp::find_block(&doc.blocks, block?)?;
            let mut had: Vec<String> = piece(old).map(str::to_string).into_iter().collect();
            Some(size(&doc.blocks) - own(old) + kept(&blocks, &mut had))
        }
        _ => None,
    }
}

/// Before the AI changes `note`: how it was.
pub(crate) fn began(lib: &Library, note: DocId) {
    with(note, of(lib, note), |_| ());
}

/// The AI changed `note`; `yes`: the person agreed to it. If it took out
/// most of the note, what's there now is what the next change is measured
/// against; a yes to any other question changes nothing here.
pub(crate) fn changed(lib: &Library, note: DocId, yes: bool) {
    let now = of(lib, note);
    let turn = crate::ai_journal::applying_turn();
    SEEN.with_borrow_mut(|s| {
        if let Some(s) = s.iter_mut().find(|s| (s.turn, s.note) == (turn, note)) {
            s.left = now;
            if yes && now * LEFT < s.began {
                s.began = now;
            }
        }
    });
}

/// The AI made `note`: all that's in it is its own.
pub(crate) fn made(lib: &Library, note: DocId) {
    let now = of(lib, note);
    with(note, now, |s| s.began = 0);
}

/// Turn `turn` is over.
pub(crate) fn forget(turn: u64) {
    SEEN.with_borrow_mut(|s| s.retain(|s| s.turn != Some(turn)));
}

#[cfg(test)]
#[path = "emptying_tests.rs"]
mod tests;
