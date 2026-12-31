//! The chat history's search, inside the chats (the owner, 2026-12-28):
//! besides the titles, what was said in each chat. A chat found by its
//! words opens at the message that has them, with the words marked.
//!
//! What was said is read when the list opens, in the background, and kept
//! in memory only. A search is then answered at once, as it's typed.

use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::persistence::{self, ChatSummary};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::search::{match_ranges, query_words};
use learning_skills_core::{Block, BlockKind, RichText};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// The found message's words stand this far under the room's top.
const UNDER_TOP: f32 = 24.;
/// Frames in which the view is put at the message, until it stays there
/// (what's above it may be laid out higher or lower at first).
const FRAMES: u8 = 10;
/// In a row: this much of the text before the words, and in all.
const BEFORE: usize = 16;
const SNIPPET: usize = 90;

/// A message as it's searched: as drawn (a reply without its Markdown),
/// and in lower case.
struct Said {
    text: String,
    lower: String,
}

/// The history's search, per window.
#[derive(Default)]
pub struct ChatSearch {
    /// Every chat's messages, oldest first; `None` until they're read.
    said: Option<HashMap<i64, Vec<Said>>>,
    reading: Option<Task<()>>,
    /// The chats found by what was said, and the piece shown of each.
    found: HashMap<i64, String>,
    /// The words searched for.
    words: Vec<String>,
    jump: Option<Jump>,
}

/// The message a chat was opened at.
struct Jump {
    /// The chat as shown then (`Chat::shown`).
    shown: u64,
    line: usize,
    words: Vec<String>,
    /// The reply as parsed when its words were marked: read again (it
    /// streams), it's marked again.
    marked: Option<std::time::Instant>,
    /// Frames left to put the view there.
    frames: Rc<Cell<u8>>,
}

/// The words drawn of `blocks`, those under them too, each text as `shown`
/// gives it.
pub(crate) fn blocks_text(blocks: &[Block], shown: &dyn Fn(&RichText) -> String) -> Vec<String> {
    fn walk(blocks: &[Block], shown: &dyn Fn(&RichText) -> String, out: &mut Vec<String>) {
        for b in blocks {
            match &b.kind {
                // Drawn as a picture.
                BlockKind::Code { lang: Some(l) } if l.trim().eq_ignore_ascii_case("svg") => {}
                BlockKind::Table(t) => out.extend(t.rows.iter().flatten().map(|c| shown(&c.text))),
                _ => out.push(shown(&b.text)),
            }
            walk(&b.children, shown, out);
        }
    }
    let mut out = Vec::new();
    walk(blocks, shown, &mut out);
    out
}

/// What's drawn of a message: a reply's Markdown as its words, yours as
/// typed. `None`: not a message.
fn shown_text(l: &Line) -> Option<String> {
    match l {
        Line::User(t) => Some(t.clone()),
        Line::Assistant(t) => Some(blocks_text(&learning_skills_core::format::markdown::from_markdown(t), &|t| t.text.clone()).join("\n")),
        Line::System(_) | Line::Error(_) => None,
    }
}

pub(crate) fn has_all(lower: &str, words: &[String]) -> bool {
    !words.is_empty() && words.iter().all(|w| lower.contains(w.as_str()))
}

/// The last message of `log` that has every one of `words`.
fn line_with(log: &[Line], words: &[String]) -> Option<usize> {
    log.iter().rposition(|l| shown_text(l).is_some_and(|t| has_all(&t.to_lowercase(), words)))
}

/// `text` around the first of `words`, on one line.
pub fn snippet(text: &str, words: &[String]) -> String {
    around(text, words, BEFORE, SNIPPET)
}

/// `snippet`, with up to `before` characters before the words, and `max`
/// in all.
pub(crate) fn around(text: &str, words: &[String], before: usize, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let at = match_ranges(&line, words).first().map_or(0, |r| r.start);
    // From the start of a word, if there's one near.
    let from = line[..at].char_indices().rev().take(before).last().map_or(at, |(i, _)| i);
    let from = if from == 0 { 0 } else { line[from..at].find(' ').map_or(at, |i| from + i + 1) };
    let rest: String = line[from..].chars().take(max).collect();
    let cut = from + rest.len() < line.len();
    format!("{}{rest}{}", if from > 0 { "\u{2026}" } else { "" }, if cut { "\u{2026}" } else { "" })
}

impl ChatSearch {
    /// The list is opened, or `query` was typed: the chats found.
    pub(crate) fn search(&mut self, query: &str) {
        self.words = query_words(query);
        self.found.clear();
        let Some(said) = self.said.as_ref().filter(|_| !self.words.is_empty()) else { return };
        for (id, lines) in said {
            if let Some(l) = lines.iter().rev().find(|l| has_all(&l.lower, &self.words)) {
                self.found.insert(*id, snippet(&l.text, &self.words));
            }
        }
    }

    /// The piece shown of chat `id`, and its marked words.
    pub fn piece(&self, id: i64) -> Option<(SharedString, Vec<std::ops::Range<usize>>)> {
        let s = self.found.get(&id)?;
        Some((s.clone().into(), match_ranges(s, &self.words)))
    }

    /// The chats are still being read for the first time.
    pub fn reading(&self) -> bool {
        self.said.is_none() && self.reading.is_some()
    }

    /// `by_title`, then the other chats found by what was said in them,
    /// newest first. After, so a chat already listed keeps its row when
    /// the chats have been read.
    pub fn with_said(&self, by_title: Vec<ChatSummary>, chats: &[ChatSummary]) -> Vec<ChatSummary> {
        let mut more: Vec<ChatSummary> = chats.iter().filter(|c| self.found.contains_key(&c.id) && !by_title.iter().any(|t| t.id == c.id)).cloned().collect();
        more.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
        by_title.into_iter().chain(more).collect()
    }
}

impl Workspace {
    /// The history opens with its search field: every chat is read again.
    pub(crate) fn read_chats_to_search(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<i64> = self.sh(cx).chats.iter().map(|c| c.id).collect();
        let conn = match persistence::open() {
            Ok(c) => c,
            Err(e) => return eprintln!("learning-skills-app: the chats weren't read to search them: {e}"),
        };
        let read = cx.background_executor().spawn(async move {
            ids.into_iter()
                .map(|id| {
                    let lines = persistence::chat_lines_in(&conn, id);
                    let said = lines.iter().filter_map(shown_text).map(|text| Said { lower: text.to_lowercase(), text });
                    (id, said.collect())
                })
                .collect::<HashMap<_, _>>()
        });
        self.ai_header.search.reading = Some(cx.spawn(async move |this, cx| {
            let said = read.await;
            let _ = this.update(cx, |ws, cx| {
                ws.ai_header.search.said = Some(said);
                ws.ai_header.search.reading = None;
                ws.search_chats(cx);
            });
        }));
    }

    /// The search field's text changed.
    pub(crate) fn search_chats(&mut self, cx: &mut Context<Self>) {
        let query = self.ai_header.history_field.read(cx).text().to_string();
        self.ai_header.search.search(&query);
        cx.notify();
    }

    /// Chat `id`, just opened from the list, is shown at the message its
    /// search found, if it was found by one.
    pub(crate) fn jump_to_found(&mut self, id: i64, cx: &mut Context<Self>) {
        self.unmark_found(cx);
        let words = std::mem::take(&mut self.ai_header.search.words);
        if !self.ai_header.search.found.contains_key(&id) {
            return;
        }
        let c = self.chat.read(cx);
        // Not opened (a reply streams).
        if c.current_chat != Some(id) {
            return;
        }
        let Some(line) = line_with(&c.agent_log, &words) else { return };
        self.ai_header.search.jump = Some(Jump { shown: c.shown, line, words, marked: None, frames: Rc::new(Cell::new(FRAMES)) });
    }

    /// The words marked in the chat aren't any more.
    pub(crate) fn unmark_found(&mut self, cx: &mut Context<Self>) {
        let Some(j) = self.ai_header.search.jump.take() else { return };
        if let Some(v) = self.reply_views.get(&j.line) {
            v.editor.update(cx, |ed, cx| {
                ed.mark(&[]);
                cx.notify();
            });
        }
    }

    /// Before the chat is drawn: the found message's words are marked, and
    /// the end isn't followed.
    pub(crate) fn mark_found(&mut self, cx: &mut Context<Self>) {
        let shown = self.chat.read(cx).shown;
        let Some(j) = &mut self.ai_header.search.jump else { return };
        if j.shown != shown {
            self.ai_header.search.jump = None;
            return;
        }
        let Some(v) = self.reply_views.get(&j.line).filter(|v| j.marked != Some(v.parsed_at)) else { return };
        let first = j.marked.replace(v.parsed_at).is_none();
        let words = j.words.clone();
        v.editor.update(cx, |ed, cx| {
            ed.mark(&words);
            cx.notify();
        });
        if first {
            self.sent.unfold(j.line);
            self.move_chat(px(0.));
        }
    }

    /// A found piece is being gone to in line `i`.
    pub(crate) fn looks_for(&self, i: usize) -> bool {
        self.ai_header.search.jump.as_ref().is_some_and(|j| j.line == i && j.frames.get() > 0)
    }

    /// Drawn after the chat: moves it to the found words, for the frame
    /// after this one.
    pub(crate) fn go_to_found(&self) -> Option<impl IntoElement + use<>> {
        let j = self.ai_header.search.jump.as_ref().filter(|j| j.marked.is_some() && j.frames.get() > 0)?;
        let (frames, words, scroll) = (j.frames.clone(), j.words.clone(), self.agent_scroll.clone());
        let editor = self.reply_views.get(&j.line)?.editor.clone();
        let go = canvas(
            move |_, window, cx| {
                frames.set(frames.get() - 1);
                // Not laid out yet: looked for again in the next frame.
                let Some(top) = editor.read(cx).marked_top(&words) else { return window.request_animation_frame() };
                let at = scroll.offset();
                let y = (at.y + scroll.bounds().top() + px(UNDER_TOP) - top).clamp(-scroll.max_offset().y, px(0.));
                if (y - at.y).abs() < px(1.) {
                    return frames.set(0);
                }
                scroll.set_offset(point(at.x, y));
                window.request_animation_frame();
            },
            |_, _, _, _| {},
        );
        Some(go.absolute().size_0())
    }
}

/// A row's second line: the piece of the chat that was found.
pub(crate) fn piece_line(text: SharedString, marks: Vec<std::ops::Range<usize>>) -> StyledText {
    let bold = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
    StyledText::new(text).map(|t| t.with_highlights(marks.into_iter().map(|r| (r, bold))))
}

#[cfg(test)]
#[path = "chat_search_tests.rs"]
mod tests;
