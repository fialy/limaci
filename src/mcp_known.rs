//! What the AI knows of a note: how it was when the AI last read it.
//!
//! The AI writes a whole note, or replaces a block, from what it read. If
//! a person or a sync changed that since, the write would take their
//! change out unseen: it's refused, and the AI reads the note again. Kept
//! in memory only, as fingerprints, for each turn; a note no reading is
//! known of is written as ever. Recordings that begin, run or end and empty
//! lines don't count: those are kept in any case (`reads`,
//! `same::spacing`). A recording's name does: it's the person's words.

use learning_skills_core::ai_access::AiAccess;
use learning_skills_core::{Block, BlockKind, DocId, Library};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What the AI is told when the note it rewrites has changed.
pub(crate) const NOTE_CHANGED: &str = "The note was changed after you read it, so nothing was changed. Read it again, and keep what was added when you write it.";

/// The same for a block it replaces.
pub(crate) const BLOCK_CHANGED: &str = "That block was changed after you read it, so nothing was changed. Read the note again first.";

/// Either, once it has happened `ENOUGH` times: another way.
pub(crate) const KEEPS_CHANGING: &str = "The note keeps being changed while you work on it, so nothing was changed. Don't try that again: change other single blocks or add text instead, and tell the user why.";

/// So many refusals for one note in a turn, and the AI is told another way.
const ENOUGH: u8 = 3;

/// So many notes are remembered; the oldest is forgotten first.
const MOST: usize = 512;

/// A note as it is: its text as the AI is shown it, and each block's own.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct State {
    body: Option<u64>,
    blocks: HashMap<u64, u64>,
    /// The names of the finished recordings with each file (a copied block
    /// has the same one).
    names: HashMap<String, Vec<String>>,
    /// The file each recording's block has.
    files: HashMap<u64, String>,
}

impl State {
    /// A recording has the same file as one in `then` and a name that none
    /// of those left has.
    fn renamed(&self, then: &State, file: Option<&String>) -> bool {
        then.names.iter().filter(|(f, _)| file.is_none_or(|g| g == *f)).any(|(f, was)| {
            let mut left = was.clone();
            self.names.get(f).into_iter().flatten().any(|n| match left.iter().position(|w| w == n) {
                Some(i) => {
                    left.remove(i);
                    false
                }
                None => true,
            })
        })
    }
}

struct Known {
    turn: Option<u64>,
    note: DocId,
    state: State,
    refused: u8,
}

thread_local! {
    static KNOWN: RefCell<Vec<Known>> = const { RefCell::new(Vec::new()) };
}

/// The recording a line of Markdown is: its file and name.
fn clip(line: &str) -> Option<(String, String)> {
    let line = line.trim_start();
    // One that's linked to has its anchor after it.
    let line = line.rsplit_once(" ^").map_or(line, |(l, _)| if l.ends_with("-->") { l } else { line });
    if !line.starts_with("<!-- audio: ") {
        return None;
    }
    let read = learning_skills_core::format::markdown::from_markdown(line);
    let [b] = &read[..] else { return None };
    let BlockKind::Audio { src, .. } = &b.kind else { return None };
    Some((src.clone(), b.clip_name().unwrap_or_default().to_string()))
}

/// A text's fingerprint, without its recordings and empty lines, and the
/// finished recordings' names.
fn print(md: &str) -> (u64, HashMap<String, Vec<String>>) {
    let mut h = DefaultHasher::new();
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    for line in md.lines().map(str::trim_end).filter(|l| !l.trim_start().is_empty()) {
        match clip(line) {
            Some((file, name)) if !file.is_empty() => names.entry(file).or_default().push(name),
            Some(_) => {}
            None => line.hash(&mut h),
        }
    }
    (h.finish(), names)
}

fn prints(blocks: &[Block], out: &mut HashMap<u64, u64>) {
    for b in blocks {
        if !matches!(b.kind, BlockKind::Audio { .. }) {
            out.insert(b.id.0, print(&super::block_markdown(b)).0);
        }
        prints(&b.children, out);
    }
}

fn files(blocks: &[Block], out: &mut HashMap<u64, String>) {
    for b in blocks {
        if let BlockKind::Audio { src, .. } = &b.kind {
            out.insert(b.id.0, src.clone());
        }
        files(&b.children, out);
    }
}

/// Note `id` as it is now.
pub(crate) fn state(lib: &Library, access: &AiAccess, id: DocId) -> State {
    let Some(doc) = lib.get(id) else { return State::default() };
    let md = access.body_for_ai(lib, doc, &mut crate::ai_lock::LINKS.lock().unwrap_or_else(|e| e.into_inner()));
    let (mut blocks, mut clips) = (HashMap::new(), HashMap::new());
    prints(&doc.blocks, &mut blocks);
    files(&doc.blocks, &mut clips);
    let (body, names) = print(&md);
    State { body: Some(body), blocks, names, files: clips }
}

/// `f` on what `turn` knows of `note`, made if there's nothing yet.
fn with(turn: Option<u64>, note: DocId, f: impl FnOnce(&mut Known)) {
    KNOWN.with_borrow_mut(|k| {
        let i = k.iter().position(|k| (k.turn, k.note) == (turn, note)).unwrap_or_else(|| {
            if k.len() >= MOST {
                k.remove(0);
            }
            k.push(Known { turn, note, state: State::default(), refused: 0 });
            k.len() - 1
        });
        f(&mut k[i]);
    });
}

fn this_turn() -> Option<u64> {
    crate::ai_journal::applying_turn()
}

/// The AI has read note `id`, which is `now`.
pub(super) fn read(id: DocId, now: State) {
    with(this_turn(), id, |k| k.state = now);
}

/// It was shown one block, whole. (A recording's name isn't taken from
/// here.)
pub(super) fn read_one(id: DocId, b: &Block) {
    with(this_turn(), id, |k| prints(&[Block { children: Vec::new(), ..b.clone() }], &mut k.state.blocks));
}

/// Turn `turn` was given note `id` in a message, as `md` (its body as
/// `body_for_ai` has it).
pub(crate) fn given(turn: u64, id: DocId, md: &str) {
    let (body, names) = print(md);
    with(Some(turn), id, |k| (k.state.body, k.state.names) = (Some(body), names));
}

/// What a chat's turn `from` knew, its next turn `to` knows.
pub(crate) fn carry(from: u64, to: u64) {
    KNOWN.with_borrow_mut(|k| {
        for k in k.iter_mut().filter(|k| k.turn == Some(from)) {
            (k.turn, k.refused) = (Some(to), 0);
        }
    });
}

/// Another chat is shown: what `turn` knew was the last one's.
pub(crate) fn forget(turn: u64) {
    KNOWN.with_borrow_mut(|k| k.retain(|k| k.turn != Some(turn)));
}

/// The AI itself changed note `id` from `was` to `now`: what it knew of
/// it, it still knows; what had changed before that, it still doesn't.
pub(crate) fn changed_by_ai(id: DocId, was: &State, now: &State) {
    with(this_turn(), id, |k| {
        if k.state.body == was.body {
            k.state.body = now.body;
        }
        for (file, name) in &mut k.state.names {
            if was.names.get(file) == Some(name)
                && let Some(n) = now.names.get(file)
            {
                name.clone_from(n);
            }
        }
        k.state.blocks.retain(|b, p| match now.blocks.get(b) {
            Some(n) => {
                if was.blocks.get(b) == Some(p) {
                    *p = *n;
                }
                true
            }
            None => false,
        });
    });
}

/// Why the AI may not write note `id`, which is `now`, or its `block`:
/// it changed since the AI read it.
pub(super) fn refusal(id: DocId, block: Option<u64>, now: &State) -> Option<&'static str> {
    let mut why = None;
    with(this_turn(), id, |k| {
        let changed = match block {
            None => k.state.body.is_some() && (k.state.body != now.body || now.renamed(&k.state, None)),
            // A block that's gone is said as such (`edit_blocks`).
            Some(b) => {
                matches!((k.state.blocks.get(&b), now.blocks.get(&b)), (Some(k), Some(n)) if k != n)
                    || now.files.get(&b).is_some_and(|f| now.renamed(&k.state, Some(f)))
            }
        };
        if changed {
            k.refused = k.refused.saturating_add(1);
            why = Some(if k.refused >= ENOUGH { KEEPS_CHANGING } else if block.is_some() { BLOCK_CHANGED } else { NOTE_CHANGED });
        }
    });
    why
}
