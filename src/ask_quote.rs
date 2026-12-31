//! The words he selected, as the AI panel shows them (the owner,
//! 2026-12-31): a quiet quote with the note's title, above the message
//! field before he sends (`ask_about::chips`) and above the question in the
//! sent bubble. Shortened for the eye only: the AI gets the selection whole
//! (`ask_about::for_model`).
//!
//! The saved chat has what it always had, "About: <title> (selection)" and
//! the question. The quotes are kept beside it while the app runs, so a
//! chat opened again after a restart shows that line. A later message in
//! the chat tells the AI the selected words again (`with_words`).

use crate::agent_panel::{HISTORY_BUDGET, Line};
use crate::ai_lock::OpenNote;
use crate::chat::Chat;
use crate::design::{color, shape};
use gpui::*;
use learning_skills_store::chat::about_line;
use std::rc::Rc;

/// A quote's rows at most, and how tall each is.
const ROWS: usize = 3;
const ROW: f32 = 18.;
/// The characters laid out: more than `ROWS` rows at the panel's widest.
const MAX: usize = 600;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quote {
    pub title: String,
    pub text: String,
}

impl Quote {
    pub fn new(title: String, part: &str) -> Quote {
        Quote { title, text: words(part) }
    }
}

/// A selection as the AI got it, whole.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Part {
    title: String,
    text: String,
}

/// What a sent message shows in place of its saved line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quoted {
    /// Its chat; `None` until that's saved.
    chat: Option<i64>,
    line: usize,
    /// The line as saved: a chat whose lines moved never shows another's.
    saved: String,
    /// His words, and the line naming whole notes if he asked about those
    /// too.
    pub seen: String,
    pub quotes: Vec<Quote>,
    /// Shared: the panel copies this at every draw.
    parts: Rc<Vec<Part>>,
}

/// What stands around a selection in an earlier message.
const START: &str = "\n\n(The text I had selected in \u{201C}";
const END: &str = "\n\n(The end of the selected text.)";
const CUT: &str = "\n\n(The rest of the selected text is left out.)";

/// `saved`, his message as the chat has it, with the selections it was
/// about: in `room` characters at most, a long one cut. As it is, if there's
/// no room for any of them.
fn with_parts(saved: &str, parts: &[Part], room: usize) -> String {
    let mut out = saved.to_string();
    let mut left = room.saturating_sub(saved.chars().count());
    for p in parts {
        let start = format!("{START}{}\u{201D}:)\n\n", p.title);
        // (`CUT` is the longer of the two ends.)
        let Some(room) = left.checked_sub(start.chars().count() + CUT.chars().count()).filter(|&r| r > 0) else { break };
        let (text, end) = match p.text.char_indices().nth(room) {
            Some((at, _)) => (&p.text[..at], CUT),
            None => (p.text.as_str(), END),
        };
        out.push_str(&start);
        out.push_str(text);
        out.push_str(end);
        left -= start.chars().count() + text.chars().count() + end.chars().count();
    }
    out
}

/// `part` to read at a glance: its lines without the empty ones and the
/// room they all start with, a table's cells without its lines.
pub(crate) fn words(part: &str) -> String {
    let rule = |l: &str| l.starts_with('|') && l.contains('-') && l.chars().all(|c| "|-: ".contains(c));
    let table = part.lines().any(|l| rule(l.trim()));
    let lines: Vec<String> = part
        .lines()
        .filter(|l| !l.trim().is_empty() && !(table && rule(l.trim())))
        .map(|l| match l.trim().strip_prefix('|').and_then(|l| l.strip_suffix('|')).filter(|_| table) {
            Some(cells) => cells.split('|').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" \u{00B7} "),
            None => l.trim_end().replace('\t', "    "),
        })
        .collect();
    let room = |l: &String| l.len() - l.trim_start_matches(' ').len();
    let all = lines.iter().map(room).min().unwrap_or(0);
    let text = lines.iter().map(|l| &l[all..]).collect::<Vec<_>>().join("\n");
    match text.char_indices().nth(MAX) {
        Some((end, _)) => format!("{}\u{2026}", &text[..end]),
        None => text,
    }
}

/// A quote: a thin line, the title with `end` at its right, and the words.
pub(crate) fn view(q: &Quote, end: Option<AnyElement>) -> Div {
    let title = div().min_w_0().flex_1().overflow_hidden().whitespace_nowrap().text_ellipsis().child(q.title.clone());
    div()
        .w_full()
        .min_w_0()
        .flex()
        .gap(px(8.))
        .text_size(px(shape::ui_small()))
        .line_height(px(ROW))
        .child(div().flex_none().w(px(2.)).rounded(px(1.)).bg(crate::design::alpha(color::muted_foreground(), 0.5)))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .child(div().w_full().flex().items_center().gap(px(4.)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).child(title).children(end))
                .child(div().w_full().min_w_0().text_color(color::muted_foreground()).line_clamp(ROWS).text_ellipsis().child(q.text.clone())),
        )
}

/// The quotes of a sent message, above its words in the bubble.
pub(crate) fn in_bubble(quotes: &[Quote]) -> Div {
    div().w_full().pt(px(6.)).pb(px(2.)).flex().flex_col().gap(px(8.)).children(quotes.iter().map(|q| view(q, None)))
}

impl Chat {
    /// What `message`, about `about`, will show once it's sent. Made before
    /// it goes: the files that go with it are named in it. `None` with
    /// nothing selected in it.
    pub(crate) fn quote_of(&self, about: &[(OpenNote, Option<String>)], message: &str) -> Option<Quoted> {
        let (mut titles, mut quotes, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        for (n, part) in about {
            let OpenNote::Shown { title, .. } = n else { continue };
            let title = crate::ask_about::shown_title(title);
            match part {
                Some(part) => {
                    quotes.push(Quote::new(title.clone(), part));
                    parts.push(Part { title, text: part.clone() });
                }
                None => titles.push(title),
            }
        }
        let own = if titles.is_empty() { message.to_string() } else { about_line(&titles.join(" \u{00B7} "), message) };
        (!quotes.is_empty()).then(|| Quoted { chat: None, line: 0, saved: String::new(), seen: self.with_files(own, String::new()).0, quotes, parts: Rc::new(parts) })
    }

    /// `quote_of`'s, for the message just put in the chat.
    pub(crate) fn keep_quote(&mut self, quote: Option<Quoted>) {
        let Some(quote) = quote else { return };
        let last = self.agent_log.iter().enumerate().rev().find_map(|(i, l)| if let Line::User(t) = l { Some((i, t.clone())) } else { None });
        let Some((line, saved)) = last else { return };
        let chat = self.current_chat;
        self.quoted.retain(|q| (q.chat, q.line) != (chat, line));
        self.quoted.push(Quoted { chat, line, saved, ..quote });
    }

    /// The chat's lines `from..to` as an AI is told them in a later message:
    /// one about a selection with its words, which the saved line hasn't.
    /// The newest get the room first (`trim_turns`), so the words of an old
    /// one never push out what was said since. (What's before a lock isn't
    /// among them: `earlier`.) `taken`: characters something else told with
    /// them needs.
    pub(crate) fn with_words(&self, from: usize, to: usize, taken: usize) -> Vec<Line> {
        let mut left = HISTORY_BUDGET.saturating_sub(taken);
        let mut out: Vec<Line> = (from..to)
            .rev()
            .filter_map(|i| {
                let line = self.agent_log.get(i)?;
                let line = match line {
                    Line::User(t) => Line::User(self.quoted(i, t).map_or_else(|| t.clone(), |q| with_parts(t, &q.parts, left))),
                    _ => line.clone(),
                };
                if let Line::User(t) | Line::Assistant(t) = &line {
                    left = left.saturating_sub(t.chars().count());
                }
                Some(line)
            })
            .collect();
        out.reverse();
        out
    }

    /// What line `line`, `saved`, shows instead of it, if it has quotes.
    pub(crate) fn quoted(&self, line: usize, saved: &str) -> Option<&Quoted> {
        self.quoted.iter().find(|q| q.chat == self.current_chat && q.line == line && q.saved == saved)
    }

    /// The chat shown has the number `id` now.
    pub(crate) fn quotes_saved_as(&mut self, id: i64) {
        self.quoted.iter_mut().filter(|q| q.chat.is_none()).for_each(|q| q.chat = Some(id));
    }

    /// Chat `id` is gone (`None`: the one never saved): its number may go
    /// to another.
    pub(crate) fn forget_quotes(&mut self, id: Option<i64>) {
        self.quoted.retain(|q| q.chat != id);
    }
}

#[cfg(test)]
#[path = "ask_quote_tests.rs"]
mod tests;
