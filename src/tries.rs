//! Tries: the recordings of one idea, made in a note one after another or
//! with Record Another Try, and those of one practice session, made while the video window was
//! open. Which they are of, and which try, is only in a recording's own
//! name, "Rivers · try 3", or with where the video was, "Practice, 27 Dec
//! 2026, 11:05 · 0:42 · try 3": nothing more is stored or synced. Tries of
//! one idea that stand together are drawn as one group (`group_at`); each
//! stays a block, and a file, of its own.
//!
//! Before sessions, each line of a video had its own tries, "Line at 0:42,
//! try 3" (`Try`): none are made any more, and those there are stay.

use learning_skills_core::{Block, BlockId, BlockKind};
use std::ops::Range;

/// More than this many numbers are shortened.
const SHOWN: usize = 7;
/// The last ones kept then.
const LAST: usize = 4;

/// A try's line, by the second it starts in, and its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Try {
    pub line: u32,
    pub n: u32,
}

/// "Line at 0:42".
pub fn line_name(line: u32) -> String {
    format!("Line at {}", clock(line))
}

impl Try {
    /// "Line at 0:42, try 3".
    pub fn name(self) -> String {
        format!("{}, try {}", line_name(self.line), self.n)
    }

    /// Only a name exactly as `name` writes it.
    pub fn parse(name: &str) -> Option<Self> {
        let (at, n) = name.strip_prefix("Line at ")?.split_once(", try ")?;
        let t = Self { line: seconds(at)?, n: n.parse().ok().filter(|n| *n > 0)? };
        (t.name() == name).then_some(t)
    }

}

/// What a group's tries have in common.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Group {
    /// A video's line, by the second it starts in.
    Line(u32),
    /// An idea, by the name its first recording had; or a practice session.
    Idea(String),
}

impl Group {
    pub fn name(&self) -> String {
        match self {
            Self::Line(l) => line_name(*l),
            Self::Idea(name) => name.clone(),
        }
    }
}

/// Between an idea's name and its try's number. Not as a person would type
/// it: two recordings someone called "Rivers, try 1" and "Rivers, try 2"
/// stay two.
const IDEA: &str = " \u{b7} try ";
/// Before where the video was.
const AT: &str = " \u{b7} ";
/// An idea's name is this long at most: a recording's, less " · try 9999".
pub const IDEA_MAX: usize = learning_skills_core::block::CLIP_NAME_MAX - 11;
/// One with where the video was in its tries' names: less " · 99:59:59" too.
const TIMED_MAX: usize = IDEA_MAX - 11;

/// How long the name of `idea`, of `blocks`, may be.
pub fn name_max(blocks: &[Block], idea: &str) -> usize {
    let timed = blocks.iter().filter_map(Numbered::of).any(|t| t.at.is_some() && t.group == Group::Idea(idea.into()));
    if timed { TIMED_MAX } else { IDEA_MAX }
}

/// A try of either kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Numbered {
    pub group: Group,
    pub n: u32,
    /// Of an idea: the second its video was at, if it was made at one.
    pub at: Option<u32>,
}

impl Numbered {
    /// "Line at 0:42, try 3", "Rivers · try 3", "Rivers · 0:42 · try 3".
    pub fn name(&self) -> String {
        match &self.group {
            Group::Line(line) => Try { line: *line, n: self.n }.name(),
            Group::Idea(name) => {
                let at = self.at.map(|s| format!("{AT}{}", clock(s))).unwrap_or_default();
                format!("{name}{at}{IDEA}{}", self.n)
            }
        }
    }

    /// Only a name exactly as `name` writes it.
    pub fn parse(name: &str) -> Option<Self> {
        if let Some(t) = Try::parse(name) {
            return Some(Self { group: Group::Line(t.line), n: t.n, at: None });
        }
        let (idea, n) = name.rsplit_once(IDEA)?;
        let timed = idea.rsplit_once(AT).filter(|(i, _)| !i.trim().is_empty()).and_then(|(i, at)| Some((i, seconds(at)?)));
        let (idea, at) = timed.map_or((idea, None), |(i, at)| (i, Some(at)));
        let t = Self { group: Group::Idea(idea.into()), at, n: n.parse().ok().filter(|n| *n > 0)? };
        (!idea.trim().is_empty() && t.name() == name).then_some(t)
    }

    /// The try `b` is: a finished recording with such a name.
    pub fn of(b: &Block) -> Option<Self> {
        b.clip_name().filter(|_| finished(b)).and_then(Self::parse)
    }

    fn is_idea(&self) -> bool {
        matches!(self.group, Group::Idea(_))
    }
}

fn finished(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Audio { .. }) && !b.kind.is_recording() && b.children.is_empty()
}

/// The name of the idea `b` is a try of.
pub fn idea_of(b: &Block) -> Option<String> {
    Numbered::of(b).filter(Numbered::is_idea).map(|t| t.group.name())
}

/// `name` for an idea of `blocks`: "Rivers (2)" when others there have it
/// already, so that two groups never become one. `but`: its own. `max`:
/// how long it may be.
pub fn free_name(blocks: &[Block], name: &str, but: &[BlockId], max: usize) -> String {
    let taken = |name: &str| {
        // As it's read again: "Rivers · 0:42" is "Rivers".
        let group = Group::Idea(name.into());
        let read = Numbered::parse(&Numbered { group: group.clone(), n: 1, at: None }.name()).map(|t| t.group);
        blocks.iter().filter(|b| !but.contains(&b.id)).filter_map(Numbered::of).any(|t| t.group == group || Some(&t.group) == read.as_ref())
    };
    let mut free = name.to_string();
    for k in 2.. {
        if !taken(&free) {
            break;
        }
        let end = format!(" ({k})");
        let short: String = name.chars().take(max - end.len()).collect();
        free = format!("{}{end}", short.trim_end());
    }
    free
}

/// What Record Another Try at `blocks[i]` does.
#[derive(Clone, Debug, PartialEq)]
pub struct Another {
    /// An ordinary recording becomes the first try: its new name.
    pub first: Option<String>,
    /// Where the new one goes, and what it's called.
    pub at: usize,
    pub tried: Numbered,
}

/// `shown`: the name `blocks[i]` shows. `Err`: why it can't be.
pub fn another(blocks: &[Block], i: usize, shown: &str) -> Result<Another, &'static str> {
    let b = &blocks[i];
    if let Some(t) = Numbered::of(b).filter(Numbered::is_idea) {
        // One above the highest there is, also of those moved away.
        let last = blocks.iter().filter_map(Numbered::of).filter(|o| o.group == t.group).map(|o| o.n).max().unwrap_or(t.n);
        let at = group_at(blocks, i, None).map_or(i + 1, |r| r.end);
        return Ok(Another { first: None, at, tried: Numbered { group: t.group, n: last.saturating_add(1), at: None } });
    }
    if b.hidden_words() {
        return Err("Give this recording a name first, with Rename.");
    }
    if shown.chars().count() > IDEA_MAX {
        return Err("This recording\u{2019}s name is too long to number its tries. Shorten it first, with Rename.");
    }
    let group = Group::Idea(free_name(blocks, shown, &[], IDEA_MAX));
    let first = Numbered { group: group.clone(), n: 1, at: None }.name();
    Ok(Another { first: Some(first), at: i + 1, tried: Numbered { group, n: 2, at: None } })
}

/// What a recording started in a note, in its empty block `blocks[i]`, is:
/// the next try of the ones right above it, and the last of those; or else
/// the first one of its own, called `name`. `apart`: never theirs. A
/// recording from before that isn't a try stays as it is.
pub fn started(blocks: &[Block], i: usize, name: &str, apart: bool) -> (Numbered, Option<usize>) {
    let above = i.checked_sub(1).filter(|a| !apart && idea_of(&blocks[*a]).is_some());
    match above.and_then(|a| Some((another(blocks, a, "").ok()?.tried, a))) {
        Some((tried, a)) => (tried, Some(a)),
        None => (Numbered { group: Group::Idea(free_name(blocks, name, &[], IDEA_MAX)), n: 1, at: None }, None),
    }
}

/// What `t` is called now that it ends: the idea may have been given
/// another name while it ran. `beside`: the try it was asked for at, which
/// tells; without that one, it keeps the name it started with.
pub fn settled(blocks: &[Block], beside: Option<BlockId>, t: Numbered) -> Numbered {
    let now = beside.and_then(|id| blocks.iter().find(|b| b.id == id)).and_then(Numbered::of);
    match now.filter(|o| o.is_idea() && t.is_idea()) {
        Some(o) => Numbered { group: o.group, ..t },
        None => t,
    }
}

/// `crate::clip::clock` is for floats, which can't tell the seconds of
/// very long videos apart.
pub fn clock(s: u32) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// The seconds of a time exactly as `clock` writes it.
fn seconds(at: &str) -> Option<u32> {
    let mut s = 0u32;
    for part in at.split(':') {
        s = s.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    (clock(s) == at).then_some(s)
}

/// The group block `i` is drawn in: the tries of its line or idea right
/// before and after it. Not `but`, one that's being recorded again. An
/// idea's numbers go up: where they don't, a copy of the group begins.
pub fn group_at(blocks: &[Block], i: usize, but: Option<BlockId>) -> Option<Range<usize>> {
    let try_at = |i: usize| blocks.get(i).filter(|b| Some(b.id) != but).and_then(|b| Some((Numbered::of(b)?, b.depth)));
    let goes_on = |a: &(Numbered, u8), b: &(Numbered, u8)| (&a.0.group, a.1) == (&b.0.group, b.1) && (!a.0.is_idea() || a.0.n < b.0.n);
    let mine = try_at(i)?;
    let (mut start, mut end) = (i, i + 1);
    let mut next = mine.clone();
    while let Some(t) = start.checked_sub(1).and_then(try_at).filter(|t| goes_on(t, &next)) {
        (start, next) = (start - 1, t);
    }
    let mut last = mine;
    while let Some(t) = try_at(end).filter(|t| goes_on(&last, t)) {
        (end, last) = (end + 1, t);
    }
    Some(start..end)
}

/// The tries of one session: every one in `blocks` of the idea that the
/// last of `made` still there is of, by the name it has now.
pub fn of_session(blocks: &[Block], made: &[BlockId]) -> Vec<(BlockId, u32)> {
    let Some(idea) = last_made(blocks, made).and_then(|i| idea_of(&blocks[i])) else { return Vec::new() };
    let all = blocks.iter().filter_map(|b| Some((b.id, Numbered::of(b)?)));
    all.filter(|(_, t)| t.group == Group::Idea(idea.clone())).map(|(id, t)| (id, t.n)).collect()
}

/// Where the last of `made` that's still a try is in `blocks`.
pub fn last_made(blocks: &[Block], made: &[BlockId]) -> Option<usize> {
    made.iter().rev().find_map(|id| blocks.iter().position(|b| b.id == *id && idea_of(b).is_some()))
}

/// Whether two stretches of a video are mostly the same one.
pub fn same_line(a: (f32, f32), b: (f32, f32)) -> bool {
    let both = a.1.min(b.1) - a.0.max(b.0);
    both > 0. && both / (a.1.max(b.1) - a.0.min(b.0)) >= 0.5
}

/// Which of `n` numbers are shown, by place, with `chosen` among them:
/// all up to seven, else the first, the chosen one and the last four.
/// `None` where some are left out.
pub fn shortened(n: usize, chosen: usize, all: bool) -> Vec<Option<usize>> {
    if all || n <= SHOWN {
        return (0..n).map(Some).collect();
    }
    let mut out = Vec::new();
    let mut next = 0;
    for i in (0..n).filter(|i| *i == 0 || *i == chosen || *i >= n - LAST) {
        match i - next {
            0 => {}
            // One left out takes as much room as the dots.
            1 => out.push(Some(next)),
            _ => out.push(None),
        }
        out.push(Some(i));
        next = i + 1;
    }
    out
}

#[cfg(test)]
#[path = "tries_tests.rs"]
pub(crate) mod tests;
