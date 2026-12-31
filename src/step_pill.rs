//! What the AI did in a turn, as one grey line under its answer: Copy, a
//! short summary and, at the right end, Undo; a click opens every step
//! under it. No box of its own (the owner, 2026-12-30: what was a pill with
//! an edge and a tick, and a second list above the message field, "settles"
//! into this one line). While the turn runs it says the step under way, with
//! the turning mark where Copy will be, so no word moves when it ends.
//!
//! Opened, up to `EACH` steps are listed in order. More are grouped
//! (`listed`): the changes first, one row a note, then what didn't work, in
//! full, then one row for each other kind. A long group shows its first
//! `FIRST` rows and "Show 3 more". Nothing in it scrolls by itself.
//!
//! It follows the text (the owner's "A", 2026-12-27): directly under your
//! message until there's text, then directly under the last of it, also
//! once the turn is over; what's said of the turn ("Stopped") is below it.
//! The text never moves for it: when the text grows, the line glides down
//! (`Slide`) and uncovers the new line.
//!
//! What it says is worked out from the chat's lines (`turns`, `summary`);
//! nothing is stored. How it gets from one step to the next is `Stage`,
//! this window's own: it shows each step for `MIN` at least and then goes
//! to the newest, and only the drawing waits, never the turn. Frames are
//! asked for only while something changes; its mark, a line that draws
//! itself (`line_mark`), moves in the scene.
//!
//! It's the "One line" look (`live_steps::Look`); "Last three" is drawn by
//! `agent_panel::steps_block`.

use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::design::tooltip::Tipped;
use crate::design::{Pointer, color, icon, motion, shape};
use crate::line_mark::{self, Mark};
use crate::live_steps::{self, Kind, Opens, Shown, Step, Uid};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::DocId;
use learning_skills_core::ai_access::AiAccess;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Each step shows this long at least, before the next takes its place.
pub(crate) const MIN: Duration = Duration::from_millis(500);
/// A state between two steps ("Thinking…") shows only once it has lasted
/// this long, and gives way to a step as soon as it has been seen this long.
const STATE: Duration = Duration::from_millis(250);
const ICON_OUT: Duration = Duration::from_millis(260);
const ICON_IN: Duration = Duration::from_millis(380);
const WORDS_OUT: Duration = Duration::from_millis(140);
const WORDS_IN: Duration = Duration::from_millis(220);
/// The new words start as the old ones are going.
const WORDS_LAG: Duration = Duration::from_millis(80);
const GLIDE: Duration = Duration::from_millis(380);
/// Down to under the text's new line.
const MOVE: Duration = Duration::from_millis(240);

/// How small a small icon is as it comes and goes.
const SMALLEST: f32 = 0.5;

pub(crate) const HEIGHT: f32 = 24.;
/// Between the text and the line.
pub(crate) const GAP: f32 = 4.;
/// Copy's place, and while the turn runs its mark's.
const SLOT: f32 = crate::design::button::INLINE;
const SLOT_GAP: f32 = 2.;
/// Beside the words, for the hover and the focus ring.
const PAD: f32 = 4.;
const ICON: f32 = line_mark::SIDE;
/// The finished steps' small icons, and how many.
const SMALL: f32 = 13.;
const SMALL_GAP: f32 = 5.;
const TALLY: usize = 3;

/// Up to this many steps are listed one by one; more are grouped.
const EACH: usize = 5;
/// A longer group shows this many rows first (all, when only one would be
/// hidden).
const FIRST: usize = 5;
const ROW_GAP: f32 = 3.;
/// A group's own rows stand this far in.
const INSET: f32 = 18.;
/// This many of the notes a step found are listed (a list of every note at
/// the top level can be hundreds).
const HITS: usize = 50;

// ---- what it says ----

/// One turn's pill.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Turn {
    /// The line after your message: which pill it is, wherever it's drawn.
    pub before: usize,
    /// The line of the last text so far: it's drawn under that one, or
    /// under your message (before `before`) while there's none.
    pub last_text: Option<usize>,
    pub running: bool,
    /// Every step, in order.
    pub steps: Vec<Shown>,
    /// The step running now, by its line.
    pub now: Option<usize>,
    pub stopped: bool,
    /// Its summary, once it was drawn finished.
    said: OnceCell<Summary>,
}

impl Turn {
    /// A finished turn of these steps.
    #[cfg(test)]
    pub fn of_steps(steps: Vec<Shown>) -> Self {
        Turn { before: 1, last_text: None, running: false, steps, now: None, stopped: false, said: OnceCell::new() }
    }

    /// Its steps are opened under this line's number (`Chat::opened_steps`).
    pub fn key(&self) -> Option<usize> {
        self.steps.first().map(|s| s.at)
    }

    /// The steps to open: while it runs, not the one the pill says.
    pub fn listed(&self) -> impl Iterator<Item = &Shown> {
        self.steps.iter().filter(|s| Some(s.at) != self.now)
    }
}

/// The finished turns as last worked out, so a long chat's aren't again in
/// every frame: the showing of a chat they're from, and each by its first
/// line, with what it was made of (`made_of`).
type Known = (u64, HashMap<usize, (u64, Rc<Turn>)>);

/// All that a finished turn's pill is made of, in one number: its lines
/// `at`, and their steps.
fn made_of(log: &[Line], at: std::ops::Range<usize>, steps: &HashMap<usize, Step>) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    at.end.hash(&mut h);
    for i in at {
        if let Some(tool) = live_steps::tool_of(&log[i]) {
            (0, i, tool).hash(&mut h);
            if let Some(s) = steps.get(&i) {
                (&s.done, &s.whole, s.journal, s.failed, s.missed, s.waiting.then_some(&s.live), s.why.map(|w| w.sentence())).hash(&mut h);
                // (A step's hits are set once: their number will do.)
                match &s.opens {
                    Opens::Nothing => (0, 0, None),
                    // (Which one counts in the summary.)
                    Opens::Note(uid) => (1, 0, Some(uid)),
                    Opens::Found(ids) => (2, ids.len() as u64, None),
                }
                .hash(&mut h);
            }
            continue;
        }
        match &log[i] {
            Line::User(_) => (1, true).hash(&mut h),
            Line::Assistant(t) => (2, t.trim().is_empty()).hash(&mut h),
            Line::System(t) => (3, t == crate::chat::STOPPED).hash(&mut h),
            Line::Error(_) => (4, true).hash(&mut h),
        }
    }
    h.finish()
}

/// The turns of `log`. `now`: the running step's line. `known`: those
/// finished, kept from the last time.
fn turns(log: &[Line], streaming: bool, steps: &HashMap<usize, Step>, now: Option<usize>, known: &mut HashMap<usize, (u64, Rc<Turn>)>) -> Vec<Rc<Turn>> {
    let mut before = std::mem::take(known);
    let mut out = Vec::new();
    let mut from = 0;
    while from < log.len() {
        let to = log[from + 1..].iter().position(|l| matches!(l, Line::User(_))).map_or(log.len(), |n| from + 1 + n);
        let at = from..to;
        let running = streaming && to == log.len();
        let print = if running { 0 } else { made_of(log, at.clone(), steps) };
        if let Some(kept) = before.remove(&from).filter(|k| !running && k.0 == print) {
            out.push(kept.1.clone());
            known.insert(from, kept);
            from = to;
            continue;
        }
        let shown: Vec<Shown> = at.clone().filter(|&i| live_steps::tool_of(&log[i]).is_some()).map(|i| live_steps::shown(log, steps, i)).collect();
        // An error after the answer is the run's end, not the turn's.
        let last_text = at.clone().rev().find(|&i| matches!(&log[i], Line::Assistant(t) if !t.trim().is_empty()));
        let after = &log[shown.last().map_or(from, |s| s.at + 1)..to];
        let text = after.iter().any(|l| matches!(l, Line::Assistant(t) if !t.is_empty()));
        let turn = Rc::new(Turn {
            before: from + usize::from(matches!(log[from], Line::User(_))),
            last_text,
            running,
            stopped: !running
                && (shown.iter().any(|s| s.failed && !s.missed)
                    || log[at].iter().any(|l| matches!(l, Line::System(t) if t == crate::chat::STOPPED))
                    || !text && after.iter().any(|l| matches!(l, Line::Error(_)))),
            steps: shown,
            now: now.filter(|_| running),
            said: OnceCell::new(),
        });
        if !running {
            known.insert(from, (print, turn.clone()));
        }
        out.push(turn);
        from = to;
    }
    // Nothing said yet, and a turn runs.
    if log.is_empty() && streaming {
        out.push(Rc::new(Turn { before: 0, last_text: None, running: true, steps: Vec::new(), now: None, stopped: false, said: OnceCell::new() }));
    }
    out
}

/// A finished turn in words.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Summary {
    /// "Changed 2 notes, searched 12 times".
    pub words: String,
    /// "undone", "1 undone": of its changes, now (`undone_words`).
    pub undone: Option<String>,
    /// "1 didn't work", in the theme's red.
    pub missed: Option<String>,
    /// "then stopped".
    pub stopped: bool,
    /// The words with less in them, for a narrow panel: the changes alone,
    /// then without "notes".
    pub shorter: Vec<String>,
}

impl Summary {
    /// Its pieces as drawn: the words (red or not), and the rest after them.
    fn pieces(&self) -> Vec<(String, bool)> {
        self.with(&self.words)
    }

    /// The first form of the words that fits, or the shortest.
    fn fitting(&self, fits: impl Fn(&[(String, bool)]) -> bool) -> Vec<(String, bool)> {
        let mut out = self.pieces();
        for w in &self.shorter {
            if fits(&out) {
                break;
            }
            out = self.with(w);
        }
        out
    }

    fn with(&self, words: &str) -> Vec<(String, bool)> {
        let mut out = vec![(words.to_string(), false)];
        if let Some(u) = &self.undone {
            out.push((format!(", {u}"), false));
        }
        if let Some(m) = &self.missed {
            if words.is_empty() {
                out = vec![(m.clone(), true)];
            } else {
                out.push((", ".into(), false));
                out.push((m.clone(), true));
            }
        }
        if self.stopped {
            out.push((", then stopped".into(), false));
        }
        out
    }

    pub fn whole(&self) -> String {
        self.pieces().into_iter().map(|p| p.0).collect()
    }
}

/// How much of a turn is undone: "undone", "1 undone" (its notes that are
/// back), "1 change undone" (of several to a note), or nothing.
fn undone_words(changes: &[Change]) -> Option<String> {
    let undone = changes.iter().filter(|c| c.undone).count();
    if undone == 0 {
        return None;
    }
    if undone == changes.len() {
        // Something you changed since stays (`ai_journal::undo_line`).
        let part = changes.iter().any(|c| c.outcome.as_ref().is_some_and(|w| w.contains("except ")));
        return Some(if part { "partly undone" } else { "undone" }.into());
    }
    let of = |undone: bool| -> HashSet<DocId> { changes.iter().filter(|c| c.undone == undone).flat_map(|c| c.notes.iter().copied()).collect() };
    Some(match of(true).difference(&of(false)).count() {
        0 if undone == 1 => "1 change undone".into(),
        0 => format!("{undone} changes undone"),
        n => format!("{n} undone"),
    })
}

/// What a step counts as in the summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    Search,
    Read,
    Web,
    WebPage,
    File,
    Picture,
    Made,
    Deleted,
    Page,
    Changed,
    Other,
}

fn what(s: &Shown) -> What {
    match s.tool.as_str() {
        "create_note" => What::Made,
        "delete_note" => What::Deleted,
        "add_page" => What::Page,
        "add_svg" | crate::web_finds::ADD => What::Changed,
        crate::web_finds::FIND => What::Web,
        "view_image" => What::Picture,
        crate::attachments::TOOL => What::File,
        _ => match s.kind {
            Kind::Search => What::Search,
            Kind::Read => What::Read,
            Kind::Web => What::Web,
            Kind::Page | Kind::PageMissed => What::WebPage,
            Kind::Edit => What::Changed,
            Kind::Other => What::Other,
        },
    }
}

/// Stopped in the middle of it: not done, unless its change was made.
fn cut(s: &Shown) -> bool {
    s.failed && !s.missed && s.journal.is_none()
}

fn is_change(w: What) -> bool {
    matches!(w, What::Changed | What::Made | What::Deleted | What::Page)
}

/// Whether the step was to change a note.
pub(crate) fn changes_a_note(s: &Shown) -> bool {
    is_change(what(s))
}

/// The icon of a tool's step (its name in `assets/icons/`).
pub(crate) fn icon_of(tool: &str) -> &'static str {
    match tool {
        "search" => "search",
        "list_notes" | "outline" => "list",
        "read_note" | "get_note" => "file-text",
        "backlinks" => "link",
        "create_note" | "add_page" => "file-plus",
        "write_note" | "append_to_note" | "insert_after_block" | "replace_block" | "rename_note" => "pencil",
        "move_note" => "corner-down-right",
        "delete_note" => "trash",
        "view_image" | "add_svg" | crate::web_finds::FIND | crate::web_finds::ADD => "image",
        "WebSearch" | "WebFetch" => "globe",
        "get_context" => "app-window",
        "list_commands" | "run_command" => "terminal",
        crate::attachments::TOOL => "file",
        crate::practice_history::TOOL => "rotate-ccw-clock",
        crate::past_chats::TOOL => "search",
        _ => "snail",
    }
}

/// How many notes the steps of one kind were on: each once. `None`: one
/// of them doesn't know its note, so they're counted as steps. By uid
/// alone, whether the note is there now or locked: a number that moved
/// with a lock would tell of it.
fn notes_of<'a>(steps: impl Iterator<Item = &'a Shown>) -> Option<HashSet<Uid>> {
    steps
        .map(|s| match &s.opens {
            Opens::Note(uid) => Some(uid.clone()),
            _ => None,
        })
        .collect()
}

/// How many are left of `changed`: a note it made and then wrote in is
/// one it made.
fn not_made<T: Eq + std::hash::Hash>(changed: HashSet<T>, made: Option<HashSet<T>>) -> usize {
    made.map_or(changed.len(), |m| changed.difference(&m).count())
}

/// The finished turn in words. One step alone is its own words. A note
/// read or changed again is one note, by the steps' own uids; without
/// those, by `notes`: the notes a change touched, by its journal entry.
/// A chat opened again may have neither, and says how many changes.
pub(crate) fn summary(t: &Turn, notes: impl Fn(u64) -> Option<Vec<DocId>>) -> Summary {
    if let [s] = &t.steps[..] {
        if cut(s) {
            return Summary { words: "Stopped".into(), ..Default::default() };
        }
        return if s.missed { Summary { missed: Some(s.words.clone()), stopped: t.stopped, ..Default::default() } } else { Summary { words: s.words.clone(), stopped: t.stopped, ..Default::default() } };
    }
    let done: Vec<&Shown> = t.steps.iter().filter(|s| !s.missed && !cut(s)).collect();
    let mut kinds: Vec<(What, usize)> = Vec::new();
    for s in &done {
        let w = what(s);
        match kinds.iter_mut().find(|k| k.0 == w) {
            Some(k) => k.1 += 1,
            None => kinds.push((w, 1)),
        }
    }
    let touched = |w: What| -> Option<HashSet<DocId>> { done.iter().filter(|s| what(s) == w).map(|s| s.journal.and_then(&notes)).collect::<Option<Vec<_>>>().map(|v| v.into_iter().flatten().collect()) };
    let own = |w: What| notes_of(done.iter().copied().filter(|s| what(s) == w));
    let read = own(What::Read).map(|r| r.len());
    let changed = match (own(What::Changed), own(What::Made)) {
        (Some(c), Some(made)) => Some(not_made(c, Some(made))),
        _ => touched(What::Changed).map(|c| not_made(c, touched(What::Made))),
    };
    if changed == Some(0) && kinds.iter().any(|k| k.0 == What::Made) {
        kinds.retain(|k| k.0 != What::Changed);
    }
    // The changes first, then the biggest other kind; one that didn't work
    // takes that place.
    let missing = t.steps.iter().any(|s| s.missed);
    let (mut told, mut others): (Vec<_>, Vec<_>) = kinds.iter().copied().partition(|k| is_change(k.0));
    others.sort_by_key(|k| std::cmp::Reverse(k.1));
    let changes = told.len();
    told.extend(others.into_iter().take(match (changes, missing) {
        (0, true) => 1,
        (0, false) => 2,
        (_, true) => 0,
        (_, false) => 1,
    }));
    let words = say(&told, read, changed, false);
    let mut shorter: Vec<String> = Vec::new();
    let shortest = &told[..changes.max(1).min(told.len())];
    if shortest.len() < told.len() {
        shorter.push(say(shortest, read, changed, false));
    }
    // The nouns go before a word is cut, unless two of them share a verb
    // ("made a note, made a page").
    let verb = |w: What| match w {
        What::WebPage | What::File => What::Read,
        What::Page => What::Made,
        w => w,
    };
    if shortest.iter().map(|k| verb(k.0) as u8).collect::<HashSet<_>>().len() == shortest.len() {
        let bare = say(shortest, read, changed, true);
        if bare != *shorter.last().unwrap_or(&words) {
            shorter.push(bare);
        }
    }
    let n = t.steps.iter().filter(|s| s.missed).count();
    let missed = (n > 0).then(|| {
        if words.is_empty() && n > 1 {
            format!("{n} steps didn\u{2019}t work")
        } else if words.is_empty() {
            "A step didn\u{2019}t work".into()
        } else {
            format!("{n} didn\u{2019}t work")
        }
    });
    if words.is_empty() && missed.is_none() {
        // Stopped before any of them was done.
        return Summary { words: "Stopped".into(), ..Default::default() };
    }
    Summary { words, missed, stopped: t.stopped, shorter, undone: None }
}

/// These kinds in words, in their order. `read`, `changed`: how many
/// notes, if that's known. `bare`: "Changed 2", without what.
fn say(kinds: &[(What, usize)], read: Option<usize>, changed: Option<usize>, bare: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    for &(w, n) in kinds {
        let some = |verb: &str, thing: &str, n: usize| if bare { format!("{verb} {n}") } else if n == 1 { format!("{verb} a {thing}") } else { format!("{verb} {n} {thing}s") };
        parts.push(match w {
            What::Search if n == 1 => "searched once".into(),
            What::Search => format!("searched {n} times"),
            What::Web if n == 1 => "searched the web once".into(),
            What::Web => format!("searched the web {n} times"),
            What::Read => some("read", "note", read.unwrap_or(n)),
            What::WebPage => some("read", "web page", n),
            What::File => some("read", "file", n),
            What::Picture => some("looked at", "picture", n),
            What::Made => some("made", "note", n),
            What::Deleted => some("deleted", "note", n),
            What::Page => some("made", "page", n),
            What::Other => some("used", "tool", n),
            What::Changed => match changed.filter(|&c| c > 0) {
                Some(c) => some("changed", "note", c),
                None if bare => format!("{n} change{}", if n == 1 { "" } else { "s" }),
                None => some("made", "change", n),
            },
        });
    }
    let mut words = parts.join(", ");
    if let Some(f) = words.chars().next() {
        words.replace_range(..f.len_utf8(), &f.to_uppercase().to_string());
    }
    words
}

// ---- what it opens to ----

/// One row of the opened list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Row {
    /// A step by itself.
    Step(Shown),
    /// The changes to one note, oldest first.
    Note(Vec<Shown>),
    /// The steps of one other kind, behind a click.
    Kind(What, Vec<Shown>),
}

/// The opened list: the changes, of which only the first few may show, and
/// the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Listed {
    pub changes: Vec<Row>,
    pub rest: Vec<Row>,
}

/// `t`'s steps as listed. `notes`: those a change touched, by its journal
/// entry. While the turn runs a group only grows at its end, and the step
/// under way is the last row.
pub(crate) fn listed(t: &Turn, notes: impl Fn(u64) -> Option<Vec<DocId>>) -> Listed {
    if t.steps.len() <= EACH {
        return Listed { changes: Vec::new(), rest: t.steps.iter().cloned().map(Row::Step).collect() };
    }
    /// Which note: by the step's own uid, or by its entry's one note.
    #[derive(PartialEq)]
    enum Which {
        Uid(Uid),
        Doc(DocId),
    }
    let mut changes: Vec<(Option<Which>, Vec<Shown>)> = Vec::new();
    let mut kinds: Vec<(What, Vec<Shown>)> = Vec::new();
    let (mut wrong, mut last) = (Vec::new(), Vec::new());
    for s in &t.steps {
        let w = what(s);
        if s.waiting || Some(s.at) == t.now {
            last.push(Row::Step(s.clone()));
        } else if s.missed || cut(s) {
            wrong.push(Row::Step(s.clone()));
        } else if is_change(w) {
            let which = match (s.journal.and_then(&notes).as_deref(), &s.opens) {
                // One action on several notes is one row of its own.
                (Some([_, _, ..]), _) => None,
                (_, Opens::Note(uid)) => Some(Which::Uid(uid.clone())),
                (Some([id]), _) => Some(Which::Doc(*id)),
                _ => None,
            };
            match changes.iter_mut().find(|c| which.is_some() && c.0 == which) {
                Some(c) => c.1.push(s.clone()),
                None => changes.push((which, vec![s.clone()])),
            }
        } else {
            match kinds.iter_mut().find(|k| k.0 == w) {
                Some(k) => k.1.push(s.clone()),
                None => kinds.push((w, vec![s.clone()])),
            }
        }
    }
    let one = |steps: &mut Vec<Shown>| if steps.len() == 1 { steps.pop() } else { None };
    let changes = changes.into_iter().map(|(_, mut s)| one(&mut s).map_or_else(|| Row::Note(s), Row::Step)).collect();
    let kinds = kinds.into_iter().map(|(w, mut s)| one(&mut s).map_or_else(|| Row::Kind(w, s), Row::Step));
    let rest = wrong.into_iter().chain(kinds).chain(last).collect();
    Listed { changes, rest }
}

/// How many of `n` rows show at first; the rest are behind "Show 3 more",
/// never just one.
fn at_first(n: usize) -> usize {
    if n <= FIRST + 1 { n } else { FIRST }
}

fn times(n: usize) -> String {
    if n == 1 { "once".into() } else { format!("{n} times") }
}

/// Several changes to the note `title` in words.
fn note_words(steps: &[Shown], title: &str) -> String {
    match steps {
        [first, rest @ ..] if first.tool == "create_note" => format!("Made {title} and changed it {}", times(rest.len())),
        _ => format!("Changed {title} {}", times(steps.len())),
    }
}

/// What an undo or a redo couldn't simply put back (`ai_journal::undo_line`),
/// as the line under a row, which says "Undone" itself.
pub(crate) fn under_undone(outcome: &str) -> String {
    let rest = outcome.strip_prefix("Undone").or_else(|| outcome.strip_prefix(crate::ai_journal::REDONE)).unwrap_or(outcome).trim_start_matches([',', ';', ' ']);
    let mut c = rest.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

// ---- how it moves ----

/// What the pill shows: the running step, a state of the assistant's, or
/// the finished turn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Face {
    pub mark: Mark,
    /// The words; the pieces in red.
    pub words: Vec<(String, bool)>,
    /// The step's line.
    pub step: Option<usize>,
    /// Its icon among the small ones: they leave it out while it runs.
    pub icon: Option<&'static str>,
    /// The steps before this line may be among the small icons.
    pub upto: usize,
    pub over: bool,
    /// The whole summary, for VoiceOver and on hover, where `words` is a
    /// shorter one.
    pub whole: Option<String>,
}

impl Face {
    /// The same thing, though its words may have been learnt since.
    fn same(&self, other: &Face) -> bool {
        self.over == other.over && self.step == other.step && (self.over || self.step.is_some() || self.words == other.words)
    }

    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.0.as_str()).collect()
    }
}

/// A finished step's small icon: its line, its icon, whether it's red.
type Mini = (usize, &'static str, bool);

/// The small icons for these finished steps: each icon once, where its
/// newest step puts it, the newest at the right, `TALLY` at most; without
/// `left`, the running step's own.
fn small_icons<'a>(done: impl DoubleEndedIterator<Item = &'a Shown>, left: Option<&'static str>) -> Vec<Mini> {
    let mut out: Vec<Mini> = Vec::new();
    for s in done.rev() {
        let name = icon_of(&s.tool);
        if Some(name) == left || out.iter().any(|m| m.1 == name) {
            continue;
        }
        out.push((s.at, name, s.failed || s.missed));
        if out.len() == TALLY {
            break;
        }
    }
    out.reverse();
    out
}

/// What this window's pill is showing, and on its way from.
pub(crate) struct Stage {
    /// The turn: which showing of a chat, which turn, and its place.
    key: (u64, u64, usize),
    pub face: Face,
    since: Instant,
    /// Its mark was begun then, and the one before it.
    drawn: Instant,
    drew: Instant,
    /// Draws again when the mark's picture is finished.
    rest: line_mark::Rest,
    /// The state waiting to show, since when.
    coming: Option<(Face, Instant)>,
    was: Option<(Face, Instant)>,
    minis: Vec<Mini>,
    minis_were: Option<(Vec<Mini>, Instant)>,
    /// The width it glides from, to, since.
    width: Option<(f32, f32, Instant)>,
    /// Draws again when the step it holds has been seen long enough.
    wake: Option<Task<()>>,
    /// The turn ended without a step, so the pill went, since when.
    gone: Option<Instant>,
}

/// The running (or just finished) turn's pill on its way to its place
/// under the text. Places are counted from your message's end, so a
/// scroll, or anything above it, isn't a move of its own.
#[derive(Clone, Copy, Debug)]
struct Slide {
    key: (u64, u64, usize),
    /// The room's width: at another one the text is laid out anew, and the
    /// pill is there at once.
    width: Pixels,
    /// Where your message ends, in the window.
    message: Pixels,
    /// Its place under that.
    place: Pixels,
    /// How far from it it was drawn when it set off, and when.
    from: Pixels,
    since: Instant,
}

impl Slide {
    /// How far from its place it's drawn now.
    fn by(&self, now: Instant) -> Pixels {
        if passed(self.since, now, MOVE) { px(0.) } else { self.from * (1. - part(self.since, now, Duration::ZERO, MOVE)) }
    }

    /// `self` as laid out in this frame, from `was`, the one before.
    /// `follows`: the view goes with the end of the chat, so what the text
    /// went up by is no move of the pill's. `seen`: the window's part it
    /// can be seen in; past it nothing glides.
    fn after(mut self, was: Option<Slide>, follows: bool, seen: std::ops::Range<Pixels>) -> Slide {
        let Some(was) = was.filter(|w| (w.key, w.width) == (self.key, self.width)) else { return self };
        let grew = self.place - was.place;
        if grew.abs() < px(0.5) {
            return Slide { message: self.message, ..was };
        }
        let went = if follows { self.message - was.message } else { px(0.) };
        let from = was.by(self.since) - grew - went;
        let to = self.message + self.place;
        let (top, end) = (to.min(to + from), to.max(to + from) + px(GAP + HEIGHT));
        if end > seen.start && top < seen.end && from.abs() >= px(0.5) {
            self.from = from;
        }
        self
    }
}

fn part(since: Instant, now: Instant, lag: Duration, over: Duration) -> f32 {
    let t = now.saturating_duration_since(since).saturating_sub(lag);
    motion::ease_out(t.as_secs_f32() / over.as_secs_f32())
}

fn passed(since: Instant, now: Instant, over: Duration) -> bool {
    now.saturating_duration_since(since) >= over
}

impl Stage {
    fn new(key: (u64, u64, usize), face: Face, now: Instant) -> Stage {
        Stage { key, face, since: now, drawn: now, drew: now, rest: Default::default(), coming: None, was: None, minis: Vec::new(), minis_were: None, width: None, wake: None, gone: None }
    }

    /// Go to `to`, or wait: how much longer the shown step stays. The end
    /// of the turn never waits. `still`: without moving.
    fn go(&mut self, to: Face, now: Instant, still: bool) -> Option<Duration> {
        if self.face.same(&to) {
            self.coming = None;
            if (&self.face.words, self.face.mark) != (&to.words, to.mark) && !still {
                self.was = Some((self.face.clone(), now));
            }
            self.turn_to(to, now);
            return None;
        }
        if !to.over && !self.face.over {
            let min = if self.face.step.is_none() && to.step.is_some() { STATE } else { MIN };
            let mut left = min.saturating_sub(now.saturating_duration_since(self.since));
            if to.step.is_none() {
                let from = self.coming.take().filter(|c| c.0.same(&to)).map_or(now, |c| c.1);
                self.coming = Some((to.clone(), from));
                left = left.max(STATE.saturating_sub(now.saturating_duration_since(from)));
            } else {
                self.coming = None;
            }
            if !left.is_zero() {
                return Some(left);
            }
        }
        self.coming = None;
        let was = self.turn_to(to, now);
        self.was = (!still).then_some((was, now));
        self.since = now;
        None
    }

    /// Show `to`, and give back what was. The same picture isn't drawn
    /// again for the next step: it stands.
    fn turn_to(&mut self, to: Face, now: Instant) -> Face {
        if self.face.mark != to.mark {
            self.drew = std::mem::replace(&mut self.drawn, now);
        }
        std::mem::replace(&mut self.face, to)
    }

    fn set_minis(&mut self, to: Vec<Mini>, now: Instant, still: bool) {
        // (The same icons, of newer steps: nothing moves.)
        if self.minis.iter().map(|m| m.1).eq(to.iter().map(|m| m.1)) {
            self.minis = to;
        } else {
            let were = std::mem::replace(&mut self.minis, to);
            self.minis_were = (!still).then_some((were, now));
        }
    }

    /// Where the width is now, on its way to `to`.
    fn glide(&mut self, to: f32, now: Instant, still: bool) -> f32 {
        let at = |(from, to, since): (f32, f32, Instant)| from + (to - from) * part(since, now, Duration::ZERO, GLIDE);
        match self.width {
            Some(g) if !still && g.1 != to => self.width = Some((at(g), to, now)),
            Some(_) if !still => {}
            _ => self.width = Some((to, to, now)),
        }
        self.width.map_or(to, at)
    }

    /// Forget what's arrived; whether anything is still on its way.
    fn settle(&mut self, now: Instant) -> bool {
        self.was.take_if(|w| passed(w.1, now, ICON_IN));
        self.minis_were.take_if(|w| passed(w.1, now, ICON_OUT));
        if let Some(g) = &mut self.width
            && passed(g.2, now, GLIDE)
        {
            g.0 = g.1;
        }
        self.was.is_some() || self.minis_were.is_some() || self.width.is_some_and(|g| g.0 != g.1)
    }

    /// The small icons as drawn, each with how much of it is there.
    fn drawn_minis(&self, now: Instant) -> Vec<(Mini, f32)> {
        let Some((were, since)) = &self.minis_were else { return self.minis.iter().map(|&m| (m, 1.)).collect() };
        let t = part(*since, now, Duration::ZERO, ICON_OUT);
        let has = |l: &[Mini], m: &Mini| l.iter().any(|x| x.1 == m.1);
        let mut all: Vec<(Mini, f32)> = self.minis.iter().map(|m| (*m, if has(were, m) { 1. } else { t })).collect();
        all.extend(were.iter().filter(|m| !has(&self.minis, m)).map(|m| (*m, 1. - t)));
        all.sort_by_key(|m| m.0.0);
        all
    }
}

/// This window's own part of it.
pub(crate) struct Held {
    pub stage: RefCell<Option<Stage>>,
    /// Whether the running turn's pill was in view when last drawn: when
    /// not, the state shows above the message field.
    pub seen: Rc<Cell<bool>>,
    slide: Rc<Cell<Option<Slide>>>,
    /// While the pill is above its place: the text shows down to here.
    cut: Rc<Cell<Option<Pixels>>>,
    known: RefCell<Known>,
    /// What's opened in the lists, by the line of its (first) step.
    unfolded: RefCell<HashSet<(Fold, usize)>>,
    /// What the AI may see, as last read, and the library's state then: read
    /// again only once something was written (the rows are drawn often).
    access: RefCell<Option<(Written, Rc<Seen>)>>,
    /// Which finished answers' lines are seen (`quiet_line`).
    pub quiet: crate::quiet_line::Quiet,
}

/// The library's state: the rows this connection wrote, and the file's
/// version, which changes when another one writes.
type Written = (u64, i64);

/// What opens within an opened list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Fold {
    /// The notes a search found, and the rest of a long list of them.
    Found,
    Hits,
    /// The steps of one kind, and the rest of them.
    Kind,
    Steps,
    /// The rest of the changes.
    Changes,
}

impl Default for Held {
    fn default() -> Self {
        Held { stage: RefCell::default(), seen: Rc::new(Cell::new(true)), slide: Rc::default(), cut: Rc::default(), known: RefCell::default(), unfolded: RefCell::default(), access: RefCell::default(), quiet: Default::default() }
    }
}

/// Whether the running turn's pill can be seen.
pub(crate) fn in_view(ws: &Workspace) -> bool {
    ws.step_pill.seen.get()
}

// ---- how it's drawn ----

/// `log`'s pills, by the line after each one's message (`Turn::before`).
pub(crate) fn pills(ws: &Workspace, log: &[Line], cx: &App) -> HashMap<usize, Rc<Turn>> {
    let c = ws.chat.read(cx);
    let mut known = ws.step_pill.known.borrow_mut();
    if known.0 != c.shown {
        *known = (c.shown, HashMap::new());
        ws.step_pill.unfolded.borrow_mut().clear();
        ws.step_pill.quiet.clear();
    }
    turns(log, c.agent_streaming, &c.steps, c.running_step(), &mut known.1).into_iter().map(|t| (t.before, t)).collect()
}

/// One of a turn's changes, as the journal has it now.
#[derive(Clone, Debug)]
struct Change {
    id: u64,
    undone: bool,
    /// Undone, and can be made again; or once the ones before it are.
    redo: bool,
    may_redo: bool,
    /// What its undo, or its redo, couldn't put back.
    outcome: Option<String>,
    notes: Vec<DocId>,
    /// "14:05".
    time: String,
}

/// The turn's changes in the journal, oldest first.
fn changes(t: &Turn, lib: &learning_skills_core::Library) -> Vec<Change> {
    let ids: Vec<u64> = t.steps.iter().filter_map(|s| s.journal).collect();
    if ids.is_empty() {
        return Vec::new();
    }
    let j = crate::ai_journal::journal();
    let change = |e: &crate::ai_journal::Entry| {
        let undone = e.is_undone(lib);
        Change { id: e.id, undone, redo: e.can_redo(), may_redo: e.may_redo(), outcome: e.said(undone), notes: e.notes.iter().map(|n| n.id).collect(), time: crate::ai_journal::clock(e.at) }
    };
    j.entries.iter().filter(|e| ids.contains(&e.id) && e.can_undo()).map(change).collect()
}

/// A line that opens lights its words (the owner's pick, 2026-12-30): muted,
/// the text's own colour while it's pointed at and once it's open, a step
/// between while it's pressed. No fill, no border.
const LIT: &str = "agent-line-lit";

fn lights(d: Stateful<Div>, open: bool) -> Stateful<Div> {
    d.group(LIT).text_color(at_rest(open)).hover(|d| d.text_color(color::foreground())).active(|d| d.text_color(color::sidebar_text()))
}

/// Its arrow, lit with the words.
fn lit_chevron(open: bool, id: impl Into<ElementId>) -> Stateful<Svg> {
    icon(if open { "chevron-down" } else { "chevron-right" }, SMALL, at_rest(open))
        .id(id)
        .group_hover(LIT, |d| d.text_color(color::foreground()))
        .group_active(LIT, |d| d.text_color(color::sidebar_text()))
}

fn at_rest(open: bool) -> Hsla {
    if open { color::foreground() } else { color::muted_foreground() }
}

fn small_text() -> f32 {
    shape::ui_small()
}

/// A turn's line in `room` points, and its opened steps; `None` when it
/// has nothing to say. `copy`: the finished answer's Copy button.
pub(crate) fn view(ws: &Workspace, t: &Turn, copy: Option<AnyElement>, room: f32, window: &Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if t.steps.is_empty() && !t.running {
        return None;
    }
    let open = t.key().is_some_and(|k| ws.chat.read(cx).opened_steps.contains(&k));
    let entries = changes(t, ws.lib(cx));
    let can_open = if t.running { t.listed().next().is_some() } else { open || t.steps.len() > 1 || !entries.is_empty() || t.steps.iter().any(|s| s.missed || s.opens != Opens::Nothing) };
    let undo = undo_button(t, &entries, cx);
    let redo = redo_button(t, &entries, cx);
    let wide = |there: bool, word: &str| if there { crate::breadcrumb::text_width(word, false, small_text(), cx) + 20. } else { 0. };
    let undo_w = wide(undo.is_some(), "Undo") + wide(redo.is_some(), "Redo");
    let Drawn { mark, leaving, line } = pill(ws, t, &entries, open, can_open, (room - SLOT - SLOT_GAP - undo_w).max(HEIGHT), window, cx);
    let slot = div()
        .relative()
        .flex_none()
        .size(px(SLOT))
        .children(copy.map(|c| div().absolute().top_0().left_0().opacity(1. - leaving).child(c)))
        .children(mark);
    let row = div().flex().items_center().h(px(HEIGHT)).child(slot).child(div().ml(px(SLOT_GAP)).flex_1().min_w_0().flex().child(line)).children(undo.map(|u| u.ml(px(8.)))).children(redo.map(|r| r.ml(px(8.))));
    let rows = if open && can_open { step_rows(ws, t, &entries, cx) } else { ws.step_pill.folded(t); Vec::new() };
    if rows.is_empty() {
        // (Most are closed ones: as few elements as they can do with.)
        return Some(row.into_any_element());
    }
    let place = t.before;
    let list = div()
        .debug_selector(move || format!("agent-pill-steps-{place}"))
        .flex()
        .flex_col()
        .gap(px(ROW_GAP))
        .pt(px(2.))
        .pb(px(4.))
        .pl(px(SLOT + SLOT_GAP + PAD + 1.))
        .text_size(px(small_text()))
        .line_height(px(row_height()))
        .text_color(color::muted_foreground())
        .children(rows);
    Some(div().flex().flex_col().child(row).child(motion::fade_in(list, ("agent-pill-steps", place))).into_any_element())
}

/// Which showing of a chat, which turn, and its place.
fn key_of(ws: &Workspace, t: &Turn, cx: &App) -> (u64, u64, usize) {
    let c = ws.chat.read(cx);
    (c.shown, c.turns(), t.before)
}

/// Whether `t` is the turn that runs, or ran, in this window: its pill
/// glides (`gliding`). Any other just stands there.
pub(crate) fn moves(ws: &Workspace, t: &Turn, cx: &App) -> bool {
    t.running || ws.step_pill.stage.borrow().as_ref().is_some_and(|s| s.key == key_of(ws, t, cx))
}

/// `t`'s pill, with the gap above it, on its way to where it's laid out.
pub(crate) fn gliding(ws: &Workspace, t: &Turn, pill: AnyElement, cx: &App) -> AnyElement {
    let held = &ws.step_pill;
    let mover = Mover {
        key: key_of(ws, t, cx),
        message: t.before.checked_sub(1).map(|i| ws.sent.bubble(i)),
        slide: held.slide.clone(),
        scroll: ws.agent_scroll.clone(),
        follows: ws.agent_follow,
        still: motion::ai_panel_still(cx),
        now: cx.background_executor().now(),
    };
    Gliding { child: pill, cut: held.cut.clone(), mover: Some(mover) }.into_any_element()
}

/// The text above a `gliding` pill: its new line shows as the pill leaves
/// the place, never through it.
pub(crate) fn uncovered(ws: &Workspace, text: AnyElement) -> AnyElement {
    Gliding { child: text, cut: ws.step_pill.cut.clone(), mover: None }.into_any_element()
}

/// The two parts of the glide: the pill (with its `mover`), and the text.
struct Gliding {
    child: AnyElement,
    cut: Rc<Cell<Option<Pixels>>>,
    mover: Option<Mover>,
}

struct Mover {
    key: (u64, u64, usize),
    /// Your message's bubble, laid out before the pill in every frame.
    message: Option<crate::tree_drag::Area>,
    slide: Rc<Cell<Option<Slide>>>,
    scroll: ScrollHandle,
    follows: bool,
    still: bool,
    now: Instant,
}

impl Mover {
    /// How far from `laid`, its place, it's drawn in this frame.
    fn by(&self, laid: Bounds<Pixels>) -> Pixels {
        let Some(message) = self.message.as_ref().and_then(|m| m.get()) else { return px(0.) };
        let end = message.bottom();
        let to = Slide { key: self.key, width: laid.size.width, message: end, place: laid.top() - end, from: px(0.), since: self.now };
        let room = self.scroll.bounds();
        let s = if self.still { to } else { to.after(self.slide.get(), self.follows, room.top()..room.bottom()) };
        self.slide.set(Some(s));
        s.by(self.now)
    }
}

impl Element for Gliding {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, laid: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let by = self.mover.as_ref().map_or(px(0.), |m| m.by(laid));
        if by != px(0.) {
            window.request_animation_frame();
        }
        // (As GPUI will, so the text ends exactly where the pill is.)
        let by = window.pixel_snap(by);
        if self.mover.is_some() {
            self.cut.set((by < px(0.)).then(|| laid.top() + by));
        }
        window.with_element_offset(point(px(0.), by), |window| self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, laid: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        // (Everything is laid out before anything is painted, so the pill
        // under this text has said how far down it shows.)
        match self.cut.get().filter(|_| self.mover.is_none()) {
            Some(end) => {
                let beside = point(px(GAP), px(GAP));
                let bounds = Bounds::from_corners(laid.origin - beside, point(laid.right() + px(GAP), end.max(laid.top())));
                window.with_content_mask(Some(ContentMask { bounds }), |window| self.child.paint(window, cx));
            }
            None => self.child.paint(window, cx),
        }
    }
}

/// Under an answer whose turn ran without a step: what the pill had more
/// room than the Copy row (`copy`) that takes its place, going away. So at
/// the chat's end the text comes down softly.
pub(crate) fn leaving(ws: &Workspace, t: &Turn, copy: f32, window: &Window, cx: &App) -> Option<AnyElement> {
    if t.running || !t.steps.is_empty() || motion::ai_panel_still(cx) {
        return None;
    }
    let key = key_of(ws, t, cx);
    let now = cx.background_executor().now();
    let mut held = ws.step_pill.stage.borrow_mut();
    let since = *held.as_mut().filter(|s| s.key == key)?.gone.get_or_insert(now);
    if passed(since, now, MOVE) {
        return None;
    }
    window.request_animation_frame();
    let room = (GAP + HEIGHT - copy).max(0.) * (1. - part(since, now, Duration::ZERO, MOVE));
    Some(div().debug_selector(|| "agent-pill-room".into()).h(px(room)).into_any_element())
}

/// What a click on a step does, as far as the AI may see it now.
enum Act {
    /// Nothing: no note, or none known.
    None,
    /// Its note is locked now, or whether it is can't be read: the row is
    /// one with nothing to open, and names no note.
    Hidden,
    Note(Uid),
    /// The notes found that are still here and not locked; none: it found
    /// nothing.
    Found(Vec<(Uid, DocId)>),
}

/// The library as the steps' rows need it: what the AI may see, and which
/// note a uid is now.
pub(crate) struct Seen {
    ai: AiAccess,
    notes: HashMap<String, DocId>,
}

impl Seen {
    /// The note, if it's here and not locked.
    fn note(&self, uid: &str) -> Option<DocId> {
        self.notes.get(uid).copied().filter(|&id| self.ai.visible(id))
    }
}

fn act(s: &Shown, lib: &learning_skills_core::Library, seen: Option<&Seen>) -> Act {
    match (&s.opens, seen) {
        (Opens::Nothing, _) => Act::None,
        (Opens::Note(uid), Some(a)) if a.note(uid).is_some() => Act::Note(uid.clone()),
        // Deleted: nothing to open.
        (Opens::Note(uid), Some(a)) if !a.notes.contains_key(&**uid) => Act::None,
        (Opens::Note(_), _) => Act::Hidden,
        (Opens::Found(uids), _) if uids.is_empty() => Act::Found(Vec::new()),
        (Opens::Found(_), None) => Act::None,
        (Opens::Found(uids), Some(a)) => {
            let left: Vec<(Uid, DocId)> = uids.iter().filter_map(|u| Some((u.clone(), a.note(u).filter(|&id| lib.contains(id))?))).collect();
            // It did find some: nothing to say of them now.
            if left.is_empty() { Act::None } else { Act::Found(left) }
        }
    }
}

/// The opened list's rows (`listed`): each with its own Undo, and under a
/// kind or a search that's unfolded what's in it.
fn step_rows(ws: &Workspace, t: &Turn, entries: &[Change], cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let Some(key) = t.key() else { return Vec::new() };
    // As it's drawn: a lock made since counts.
    let seen = (t.steps.iter().any(|s| s.opens != Opens::Nothing) || entries.iter().any(|e| e.outcome.is_some())).then(|| ws.step_pill.access_now()).flatten();
    let seen = seen.as_deref();
    let Listed { changes, rest } = listed(t, |id| entries.iter().find(|e| e.id == id).map(|e| e.notes.clone()));
    let mut rows = Vec::new();
    let n = changes.len();
    let most = if ws.step_pill.is_unfolded(Fold::Changes, key) { n } else { at_first(n) };
    for r in changes.into_iter().take(most) {
        draw_row(ws, t, r, entries, seen, 0., &mut rows, cx);
    }
    rows.extend(more_row(Fold::Changes, key, n, most, "changes", 0., cx));
    for r in rest {
        draw_row(ws, t, r, entries, seen, 0., &mut rows, cx);
    }
    rows
}

/// "Show 3 more", or "Show fewer", under `most` of `n` rows. `of`: what
/// they are, for VoiceOver.
fn more_row(fold: Fold, at: usize, n: usize, most: usize, of: &str, inset: f32, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if at_first(n) == n {
        return None;
    }
    let words = if most == n { "Show fewer".to_string() } else { format!("Show {} more", n - most) };
    let el = div()
        .id(SharedString::from(format!("agent-steps-more-{fold:?}-{at}")))
        .debug_selector(move || format!("agent-steps-more-{fold:?}-{at}"))
        .role(gpui::Role::Button)
        .aria_label(if most == n { format!("{words}: {of}") } else { format!("{words} {of}") })
        .flex_none()
        .self_start()
        .ml(px(inset))
        .px(px(4.))
        .rounded(px(shape::radius()))
        .cursor_control()
        .map(|d| lights(d, false))
        .child(words)
        .on_click(cx.listener(move |ws, _, _, cx| {
            ws.step_pill.unfold(fold, at);
            cx.notify();
        }));
    Some(crate::agent_click::control(el, cx).into_any_element())
}

#[allow(clippy::too_many_arguments)]
fn draw_row(ws: &Workspace, t: &Turn, r: Row, entries: &[Change], seen: Option<&Seen>, inset: f32, rows: &mut Vec<AnyElement>, cx: &mut Context<Workspace>) {
    match r {
        Row::Step(s) => step_line(ws, t, std::slice::from_ref(&s), entries, seen, inset, rows, cx),
        Row::Note(steps) => step_line(ws, t, &steps, entries, seen, inset, rows, cx),
        Row::Kind(w, steps) => {
            let at = steps[0].at;
            let n = steps.len();
            let words = say(&[(w, n)], notes_of(steps.iter()).map(|r| r.len()), None, false);
            let open = ws.step_pill.is_unfolded(Fold::Kind, at);
            let el = div()
                .id(("agent-steps-kind", at))
                .debug_selector(move || format!("agent-steps-kind-{at}"))
                .role(gpui::Role::Button)
                .aria_expanded(open)
                .aria_label(live_steps::spoken_fold(&live_steps::spoken_group(&words, n), open))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(shape::radius()))
                .cursor_control()
                .map(|d| lights(d, open))
                .child(crate::agent_panel::step_mark(&steps[0]))
                .child(div().min_w_0().truncate().child(words.clone()))
                .child(lit_chevron(open, ("agent-kind-chevron", at)))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.step_pill.unfold(Fold::Kind, at);
                    cx.notify();
                }));
            rows.push(crate::agent_click::control(el, cx).into_any_element());
            if !open {
                return;
            }
            let most = if ws.step_pill.is_unfolded(Fold::Steps, at) { n } else { at_first(n) };
            for s in steps.iter().take(most) {
                step_line(ws, t, std::slice::from_ref(s), entries, seen, inset + INSET, rows, cx);
            }
            rows.extend(more_row(Fold::Steps, at, n, most, &format!("of {}", words.to_lowercase()), inset + INSET, cx));
        }
    }
}

/// One row for `steps`: a step, or the changes to one note. Its mark and
/// words (a click opens what it's about), its Undo, and under it why it
/// didn't work or what its undo couldn't put back.
#[allow(clippy::too_many_arguments)]
fn step_line(ws: &Workspace, t: &Turn, steps: &[Shown], entries: &[Change], seen: Option<&Seen>, inset: f32, rows: &mut Vec<AnyElement>, cx: &mut Context<Workspace>) {
    let mut s = steps[0].clone();
    let at = s.at;
    let act = act(&s, ws.lib(cx), seen);
    let mine: Vec<&Change> = entries.iter().filter(|e| steps.iter().any(|s| s.journal == Some(e.id))).collect();
    if steps.len() > 1 {
        let id = match &act {
            Act::Note(uid) => seen.and_then(|a| a.note(uid)),
            Act::Hidden => None,
            _ => mine.first().and_then(|e| e.notes.first().copied()).filter(|&id| seen.is_some_and(|a| a.ai.visible(id))),
        };
        let title = id.and_then(|id| ws.lib(cx).get(id)).map(|d| format!("\u{201C}{}\u{201D}", learning_skills_core::links::shown_title(&d.title.text)));
        s.words = match title {
            Some(title) => note_words(steps, &title),
            None if matches!(act, Act::Hidden) => note_words(steps, "a note"),
            // Gone by now: as it was said when it was made.
            None => format!("{} {}", s.words, times(steps.len())),
        };
    } else if matches!(act, Act::Hidden) {
        s.words = live_steps::stored_words(&s.tool);
    }
    let left: Vec<u64> = mine.iter().rev().filter(|e| !e.undone).map(|e| e.id).collect();
    if !mine.is_empty() && left.is_empty() {
        s.words = crate::agent_panel::undone(&s.words);
    } else if left.len() < mine.len() {
        s.words = format!("{}, {} undone", s.words, mine.len() - left.len());
    }
    // Why it didn't work; what an undo couldn't put back names its notes,
    // so none of them may be locked.
    let mut under: Vec<String> = s.why.filter(|_| s.missed).map(|w| w.sentence().to_string()).into_iter().collect();
    for e in mine.iter().filter(|e| e.notes.iter().all(|&n| seen.is_some_and(|a| a.ai.visible(n)))) {
        let line = e.outcome.as_deref().map(under_undone);
        under.extend(line.filter(|l| !under.contains(l)).into_iter().collect::<Vec<_>>());
    }
    // A search alone: the line above has its words already, so it opens
    // straight to what it found.
    let alone = !t.running && t.steps.len() == 1 && mine.is_empty() && under.is_empty() && !s.missed && !s.failed;
    if alone && matches!(&act, Act::Found(f) if f.is_empty()) {
        rows.push(div().debug_selector(move || format!("agent-step-none-{at}")).flex_none().child("Found nothing").into_any_element());
        return;
    }
    let alone = alone && matches!(act, Act::Found(_));
    let unfolded = alone || ws.step_pill.is_unfolded(Fold::Found, at);
    let button = |says: &str, cx: &mut Context<Workspace>| {
        let el = div()
            .id(("agent-step-open", at))
            .debug_selector(move || format!("agent-step-open-{at}"))
            .role(gpui::Role::Button)
            .aria_label(format!("{}. {says}", live_steps::spoken_step(&s)))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(shape::radius()))
            .cursor_control()
            .map(|d| if matches!(act, Act::Found(_)) { lights(d, unfolded) } else { d.hover(|d| d.bg(color::muted())) })
            .child(crate::agent_panel::step_mark(&s))
            .child(div().min_w_0().truncate().child(s.words.clone()));
        crate::agent_click::control(el, cx)
    };
    let what = match &act {
        Act::None | Act::Hidden => None,
        Act::Note(uid) => {
            let (uid, ids) = (uid.clone(), mine.iter().map(|e| e.id).collect::<Vec<_>>());
            Some(button("Opens the note", cx).on_click(cx.listener(move |ws, ev: &ClickEvent, window, cx| ws.open_step_note(&uid, &ids, ev.modifiers(), window, cx))).into_any_element())
        }
        Act::Found(found) if found.is_empty() => Some(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(crate::agent_panel::step_mark(&s))
                .child(div().min_w_0().truncate().child(s.words.clone()))
                .child(div().debug_selector(move || format!("agent-step-none-{at}")).flex_none().child("\u{00B7} Found nothing"))
                .into_any_element(),
        ),
        Act::Found(_) => Some(
            button(if unfolded { "Open. Hides the notes it found" } else { "Closed. Shows the notes it found" }, cx)
                .aria_expanded(unfolded)
                .child(lit_chevron(unfolded, ("agent-step-chevron", at)))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.step_pill.unfold(Fold::Found, at);
                    cx.notify();
                }))
                .into_any_element(),
        ),
    };
    let state = crate::agent_panel::RowUndo {
        undone: !mine.is_empty() && left.is_empty(),
        // Not while the turn still runs.
        left: if t.running { Vec::new() } else { left },
        redo: if t.running { Vec::new() } else { to_redo(&mine) },
        time: mine.last().map(|e| e.time.clone()),
    };
    let row = (!alone).then(|| {
        div()
            .flex_none()
            .ml(px(inset))
            .flex()
            .flex_col()
            .child(crate::agent_panel::step_row_with(&s, state, what, cx))
            .children((!under.is_empty()).then(|| {
                div().debug_selector(move || format!("agent-step-why-{at}")).pl(px(INSET)).text_size(px(shape::ui_caption())).children(under.into_iter().map(|w| div().child(w)))
            }))
            .into_any_element()
    });
    rows.extend(row);
    let inset = if alone { inset - INSET } else { inset };
    let Act::Found(found) = act else { return };
    if !unfolded {
        return;
    }
    let (n, more) = (found.len().min(HITS), found.len().saturating_sub(HITS));
    let most = if ws.step_pill.is_unfolded(Fold::Hits, at) { n } else { at_first(n) };
    for (i, (uid, id)) in found.into_iter().take(most).enumerate() {
        let title = ws.lib(cx).get(id).map(|d| learning_skills_core::links::shown_title(&d.title.text)).unwrap_or_default();
        let hit = div()
            .id(SharedString::from(format!("agent-step-hit-{at}-{i}")))
            .debug_selector(move || format!("agent-step-hit-{at}-{i}"))
            .role(gpui::Role::Button)
            .aria_label(format!("{title}. Opens the note"))
            .flex_none()
            .ml(px(inset + INSET))
            .px(px(4.))
            .rounded(px(shape::radius()))
            .cursor_control()
            .hover(|d| d.bg(color::muted()))
            .truncate()
            .text_color(color::foreground())
            .child(title)
            .on_click(cx.listener(move |ws, ev: &ClickEvent, window, cx| ws.open_step_note(&uid, &[], ev.modifiers(), window, cx)));
        rows.push(crate::agent_click::control(hit, cx).into_any_element());
    }
    if most == n && more > 0 {
        rows.push(div().flex_none().ml(px(inset + INSET + 4.)).child(format!("and {more} more")).into_any_element());
    }
    rows.extend(more_row(Fold::Hits, at, n, most, "notes it found", inset + INSET, cx));
}

impl Held {
    /// What the AI may see now; `None` when it can't be read. Asks the
    /// library only whether anything was written since (here, or by another
    /// connection).
    fn access_now(&self) -> Option<Rc<Seen>> {
        let mut held = self.access.borrow_mut();
        let mut open = false;
        crate::persistence::with_conn(|c| {
            open = true;
            let now = c.pragma_query_value(None, "data_version", |r| r.get::<_, i64>(0)).ok().map(|v| (c.total_changes(), v));
            if now.is_none() || held.as_ref().map(|h| h.0) != now {
                let seen = || Some(Rc::new(Seen { ai: crate::ai_lock::access_in(c).ok()?, notes: crate::persistence::notes_by_uid_in(c).ok()? }));
                *held = now.and_then(|now| Some((now, seen()?)));
            }
        });
        held.as_ref().filter(|_| open).map(|h| h.1.clone())
    }

    fn is_unfolded(&self, fold: Fold, at: usize) -> bool {
        self.unfolded.borrow().contains(&(fold, at))
    }

    /// What's in `fold` of step `at` shown, or away again.
    fn unfold(&self, fold: Fold, at: usize) {
        let mut unfolded = self.unfolded.borrow_mut();
        if !unfolded.remove(&(fold, at)) {
            unfolded.insert((fold, at));
        }
    }

    /// `t`'s list is closed: opened again, what's in it is too.
    fn folded(&self, t: &Turn) {
        let mut unfolded = self.unfolded.borrow_mut();
        if !unfolded.is_empty() {
            unfolded.retain(|(_, at)| t.steps.iter().all(|s| s.at != *at));
        }
    }
}

impl Workspace {
    /// A step's note clicked: opened as a link in a reply is, the chat as
    /// it is, with what the changes `ids` did there tinted. Gone, or locked
    /// since: one quiet line for both.
    fn open_step_note(&mut self, uid: &str, ids: &[u64], keys: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        use crate::editor::LinkOpen;
        let Some(id) = self.step_pill.access_now().and_then(|a| a.note(uid)).filter(|&id| self.lib(cx).contains(id)) else {
            self.editor.update(cx, |ed, cx| ed.show_notice(live_steps::Why::NoNote.sentence().into(), cx));
            return;
        };
        match LinkOpen::from_modifiers(keys) {
            LinkOpen::Here => {
                self.open(id, window, cx);
                self.light_changes(id, ids, cx);
            }
            LinkOpen::ToTheRight => self.open_to_the_right(id, window, cx),
            LinkOpen::Background => {
                self.open_in_new_tab(id, true, window, cx);
                self.refocus_editor(window, cx);
            }
        }
    }
}

/// One step's line in the opened list.
fn row_height() -> f32 {
    (small_text() * 1.6).round()
}

/// The finished turn's one Undo, for all its changes that are left, also
/// those its list doesn't show.
pub(crate) fn turn_undo(ws: &Workspace, t: &Turn, cx: &mut Context<Workspace>) -> Option<Stateful<Div>> {
    let entries = changes(t, ws.lib(cx));
    undo_button(t, &entries, cx)
}

fn undo_button(t: &Turn, entries: &[Change], cx: &mut Context<Workspace>) -> Option<Stateful<Div>> {
    let left = entries.iter().filter(|e| !e.undone).count();
    if t.running || left == 0 {
        return None;
    }
    let place = t.before;
    // All of them, newest first: what's undone when its turn comes is
    // passed over (two changes that cancel out look undone until then).
    let all: Vec<u64> = entries.iter().rev().map(|e| e.id).collect();
    let says = if left == 1 { "Undo the change".to_string() } else { format!("Undo all {left} changes") };
    Some(crate::agent_panel::undo_word(("agent-pill-undo", place), says, all, cx).debug_selector(move || format!("agent-pill-undo-{place}")))
}

/// The changes a Redo of all of them makes again, oldest first; none when
/// it could make none.
fn to_redo(entries: &[&Change]) -> Vec<u64> {
    if !entries.iter().any(|e| e.redo) {
        return Vec::new();
    }
    entries.iter().filter(|e| e.may_redo).map(|e| e.id).collect()
}

/// The finished turn's one Redo, for all its undone changes that can be
/// made again, oldest first.
fn redo_button(t: &Turn, entries: &[Change], cx: &mut Context<Workspace>) -> Option<Stateful<Div>> {
    let ids = to_redo(&entries.iter().collect::<Vec<_>>());
    if t.running || ids.is_empty() {
        return None;
    }
    let place = t.before;
    let says = if ids.len() == 1 { "Redo the change".to_string() } else { format!("Redo all {} changes", ids.len()) };
    Some(crate::agent_panel::redo_word(("agent-pill-redo", place), says, ids, cx).debug_selector(move || format!("agent-pill-redo-{place}")))
}

/// What VoiceOver says for the pill.
pub(crate) fn spoken(words: &str, steps: usize, running: bool, can_open: bool, open: bool) -> String {
    let words = words.trim_end_matches('\u{2026}');
    match (can_open, running) {
        (false, _) => words.to_string(),
        (true, true) => format!("{words}. {}", live_steps::spoken_fold(&live_steps::count_words(steps), open)),
        (true, false) => live_steps::spoken_fold(words, open),
    }
}

/// The line's parts: its mark, in Copy's place, and how much of one is
/// still going there; and its words.
struct Drawn {
    mark: Option<AnyElement>,
    leaving: f32,
    line: AnyElement,
}

#[allow(clippy::too_many_arguments)]
fn pill(ws: &Workspace, t: &Turn, entries: &[Change], open: bool, can_open: bool, room: f32, window: &Window, cx: &mut Context<Workspace>) -> Drawn {
    let now = cx.background_executor().now();
    let still = motion::ai_panel_still(cx);
    let place = t.before;
    let key = key_of(ws, t, cx);
    let to = face(ws, t, entries, room - if can_open { SMALL + SMALL_GAP } else { 0. }, cx);
    let mut held = ws.step_pill.stage.borrow_mut();
    // This turn's, if it ran in this window; any other just stands there.
    if t.running && held.as_ref().is_none_or(|s| s.key != key || s.face.over) {
        *held = Some(Stage::new(key, to.clone(), now));
        ws.step_pill.seen.set(true);
    }
    let mut other = None;
    let mine = held.as_ref().is_some_and(|s| s.key == key);
    let stage = match &mut *held {
        Some(s) if mine => s,
        _ => other.insert(Stage::new(key, to.clone(), now)),
    };
    // (Live's goes on after it ended.)
    stage.gone = None;
    match stage.go(to, now, still) {
        // The newest wait counts: a step's is shorter than a state's.
        Some(wait) => {
            stage.wake = Some(cx.spawn(async move |ws, cx| {
                cx.background_executor().timer(wait).await;
                let _ = ws.update(cx, |ws, cx| {
                    if let Some(s) = ws.step_pill.stage.borrow_mut().as_mut() {
                        s.wake = None;
                    }
                    cx.notify();
                });
            }));
        }
        None => stage.wake = None,
    }
    if mine {
        stage.rest.after(stage.face.mark, stage.drawn, cx);
    }
    let minis: Vec<Mini> = if stage.face.over {
        Vec::new()
    } else {
        small_icons(t.steps.iter().filter(|s| s.at < stage.face.upto && ![stage.face.step, t.now].contains(&Some(s.at)) && !s.waiting), stage.face.icon)
    };
    stage.set_minis(minis, now, still);

    // Its width, laid out by itself.
    let chevron = stage.face.over && can_open;
    let words_w: f32 = stage.face.words.iter().map(|w| crate::breadcrumb::text_width(&w.0, false, small_text(), cx)).sum();
    let whole = 2. * (PAD + 1.) + words_w + stage.minis.len() as f32 * (SMALL + SMALL_GAP) + if chevron { SMALL + SMALL_GAP } else { 0. };
    let fits = whole <= room;
    let width = stage.glide(whole.min(room), now, still);
    let going = stage.settle(now);
    if going {
        window.request_animation_frame();
    }
    let gliding = stage.width.is_some_and(|g| g.0 != g.1);

    let face = &stage.face;
    let red = |on: bool, d: Div| d.when(on, |d| d.debug_selector(|| "agent-pill-missed".into()).text_color(live_steps::cross_color()));
    let line = |f: &Face, cut: bool| {
        // In a narrow panel all but what went wrong gives way.
        div().flex().min_w_0().whitespace_nowrap().children(f.words.iter().enumerate().map(|(i, (w, bad))| red(*bad, div()).map(|d| if i > 0 && (*bad || w.len() < 3 || w.ends_with("undone") || !cut) { d.flex_none() } else if cut { d.min_w_0().truncate() } else { d.flex_none() }).child(w.clone())).collect::<Vec<_>>())
    };
    let since_was = stage.was.as_ref().map(|w| w.1);
    let old = stage.was.as_ref().map(|w| &w.0);
    // Another mark: the old one fades, and the new one is drawn in its
    // place (an icon comes in as the old one goes).
    let turned = old.filter(|o| o.mark != face.mark);
    let coming = turned.and(since_was).map_or(1., |s| part(s, now, Duration::ZERO, ICON_IN));
    let leaving = turned.and(since_was).map_or(0., |s| 1. - part(s, now, Duration::ZERO, ICON_OUT));
    // (A turn that didn't run here was finished long ago.)
    let since = |at: Instant| mine.then_some(at);
    let mark = |m: Mark, at: Instant, cx: &App| line_mark::mark(m, since(at), cx);
    let shows = if matches!(face.mark, Mark::Named(_)) { coming } else { 1. };
    let running = t.running;
    let icons = (face.mark != Mark::Gone || leaving > 0.).then(|| {
        let layer = |e: AnyElement, seen: f32| div().absolute().top_0().left_0().size(px(ICON)).opacity(seen).child(e);
        let side = (SLOT - ICON) / 2.;
        div()
            .debug_selector(move || if running { "agent-working-mark".into() } else { "agent-pill-icon".into() })
            .absolute()
            .top(px(side))
            .left(px(side))
            .size(px(ICON))
            .children(turned.filter(|_| leaving > 0.).and_then(|o| mark(o.mark, stage.drew, cx)).map(|m| layer(m, leaving)))
            .children(mark(face.mark, stage.drawn, cx).map(|m| layer(m, shows)))
            .into_any_element()
    });
    let changed = old.filter(|o| o.words != face.words).and(since_was);
    let words_in = changed.map_or(1., |s| part(s, now, WORDS_LAG, WORDS_IN));
    let words_out = changed.map_or(0., |s| 1. - part(s, now, Duration::ZERO, WORDS_OUT));
    let words = div()
        .debug_selector(move || if running { "agent-working-words".into() } else { "agent-pill-words".into() })
        .relative()
        .min_w_0()
        .when(gliding, |d| d.flex_1().overflow_hidden())
        .map(|d| match &face.words[..] {
            // Nothing on its way: the words themselves.
            [(w, bad)] if !gliding && changed.is_none() => red(*bad, d).truncate().child(w.clone()),
            _ => d.child(line(face, !gliding || !fits).opacity(words_in)),
        })
        .children(old.filter(|_| words_out > 0.).map(|o| line(o, false).absolute().top_0().left_0().opacity(words_out)));
    let minis: Vec<AnyElement> = stage
        .drawn_minis(now)
        .into_iter()
        .map(|((at, name, bad), t)| {
            let small = SMALLEST + (1. - SMALLEST) * t;
            let tone = if bad { live_steps::cross_color() } else { color::muted_foreground() };
            div()
                .debug_selector(move || format!("agent-pill-mini-{at}"))
                .flex_none()
                .overflow_hidden()
                .w(px((SMALL + SMALL_GAP) * t))
                .pl(px(SMALL_GAP * t))
                .child(icon(name, SMALL, tone).with_transformation(Transformation::scale(size(small, small)).with_alpha(t)))
                .into_any_element()
        })
        .collect();
    let text = face.whole.clone().unwrap_or_else(|| face.text());
    let label = {
        let c = ws.chat.read(cx);
        // The assistant's own state, in VoiceOver's words.
        if face.step.is_none() && !face.over && text == c.activity.line() { crate::ai_mark::spoken(&c.activity) } else { text }
    };
    let label = spoken(&label, t.listed().count(), t.running, can_open, open);
    // One step alone: what its row would say on hover.
    let tip = match &t.steps[..] {
        [s] if !t.running => live_steps::hover(s),
        // The whole summary, where a shorter one is drawn.
        _ => face.whole.clone(),
    };
    let open_key = t.key().filter(|_| can_open);
    let focus = open_key.map(|k| ws.edit_fold_focus.borrow_mut().entry(k).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone());
    // For the keyboard only: a click draws none.
    let ringed = focus.as_ref().is_some_and(|f| f.is_focused(window)) && window.last_input_was_keyboard();
    let measure = t.running.then(|| seen_canvas(ws, cx));
    let line = div()
        .id(("agent-pill", place))
        .debug_selector(move || format!("agent-pill-{place}"))
        .aria_label(label)
        .relative()
        .min_w_0()
        .max_w_full()
        .h(px(HEIGHT))
        .px(px(PAD))
        .when(gliding, |d| d.flex_none().w(px(width)))
        .rounded(px(shape::radius()))
        // (The ring's room, always there: nothing moves for it.)
        .border_1()
        .border_color(if ringed { color::ring() } else { gpui::transparent_black() })
        .when(ringed, |d| d.child(div().absolute().size_0().debug_selector(|| "agent-pill-ring".into())))
        .overflow_hidden()
        .flex()
        .items_center()
        .text_size(px(small_text()))
        .text_color(color::muted_foreground())
        .child(words)
        .children(minis)
        .when(chevron, |d| d.child(lit_chevron(open, ("agent-pill-chevron", place)).ml(px(SMALL_GAP))))
        // For the tests, and what reads the running turn's state.
        .when(t.running, |d| d.child(div().absolute().size_full().top_0().left_0().debug_selector(|| "agent-working".into())))
        .children(measure)
        .when_some(tip, |d, t| d.tip_wrapped(t))
        .when_some(open_key.zip(focus), |d, (k, focus)| {
            let toggle = move |ws: &mut Workspace, cx: &mut Context<Workspace>| {
                // The clicked line stays where it is: the chat doesn't go
                // on to the new end.
                ws.agent_follow = false;
                ws.sent.stay();
                ws.chat.update(cx, |c, cx| {
                    c.toggle_steps(k);
                    cx.notify();
                });
            };
            d.role(gpui::Role::Button)
                .aria_expanded(open)
                .track_focus(&focus)
                .map(|d| crate::agent_click::control(d, cx))
                // A press leaves the keys where they are.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .cursor_control()
                .map(|d| lights(d, open))
                .on_click(cx.listener(move |ws, ev: &ClickEvent, _, cx| {
                    // Enter and Space are below.
                    if !ev.is_keyboard() {
                        toggle(ws, cx);
                    }
                }))
                .on_key_down(cx.listener(move |ws, ev: &KeyDownEvent, _, cx| {
                    if matches!(ev.keystroke.key.as_str(), "enter" | "space") && !ev.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        toggle(ws, cx);
                    }
                }))
        })
        .into_any_element();
    Drawn { mark: icons, leaving, line }
}

/// What the pill has to say now, in `room` points.
fn face(ws: &Workspace, t: &Turn, entries: &[Change], room: f32, cx: &App) -> Face {
    if !t.running {
        let s = t.said.get_or_init(|| summary(t, |id| entries.iter().find(|e| e.id == id).map(|e| e.notes.clone())));
        let s = Summary { undone: undone_words(entries), ..s.clone() };
        let fits = |p: &[(String, bool)]| 2. * (PAD + 1.) + p.iter().map(|w| crate::breadcrumb::text_width(&w.0, false, small_text(), cx)).sum::<f32>() <= room;
        let words = s.fitting(fits);
        let whole = (words != s.pieces()).then(|| s.whole());
        // Copy is in the mark's place.
        return Face { mark: Mark::Gone, words, step: None, icon: None, upto: usize::MAX, over: true, whole };
    }
    let c = ws.chat.read(cx);
    let step = t.now.and_then(|at| t.steps.iter().find(|s| s.at == at));
    Face {
        mark: step.map_or_else(|| line_mark::of_state(&c.activity), |s| line_mark::of_tool(&s.tool)),
        words: vec![(c.state_words(), false)],
        step: step.map(|s| s.at),
        icon: step.map(|s| icon_of(&s.tool)),
        upto: step.map_or(c.agent_log.len(), |s| s.at),
        over: false,
        whole: None,
    }
}

/// Notes whether the pill is in the transcript's room, and draws the
/// window once more when that changed (the state above the message field).
fn seen_canvas(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let (seen, scroll, me) = (ws.step_pill.seen.clone(), ws.agent_scroll.clone(), cx.entity().downgrade());
    canvas(
        move |b, _, cx| {
            let room = scroll.bounds();
            let on = b.center().y >= room.top() && b.center().y <= room.bottom();
            if seen.replace(on) != on {
                cx.defer(move |cx| {
                    let _ = me.update(cx, |_, cx| cx.notify());
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

#[cfg(test)]
#[path = "step_pill_tests.rs"]
mod tests;
