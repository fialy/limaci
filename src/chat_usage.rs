//! What the chat's questions used, with an AI that's paid for each one
//! (OpenRouter): tokens in, tokens out and the cost, for the last question
//! and the whole chat. Behind one quiet button in the line under the field
//! (the owner, 2026-12-31: not under each answer). The numbers are the ones
//! OpenRouter reports itself, added up and never rounded up; in memory
//! only, so they count from when the app was opened.

use crate::app::Workspace;
use crate::chat::Chat;
use crate::design::menu::Popover;
use crate::design::{Pointer, color, shape};
use crate::openrouter::Spent;
use gpui::prelude::FluentBuilder;
use gpui::*;

/// Several answers together.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sum {
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// Dollars, of the answers that came with a price.
    pub cost: f64,
    /// Some came without one, or were stopped before it.
    pub missing: bool,
}

impl Sum {
    fn add(&mut self, s: &Spent) {
        self.tokens_in += s.tokens_in;
        self.tokens_out += s.tokens_out;
        match s.cost.filter(|c| c.is_finite() && *c >= 0.) {
            Some(c) => self.cost += c,
            None => self.missing = true,
        }
        self.missing |= s.unknown;
    }

    fn cost_words(&self) -> String {
        match (self.cost > 0., self.missing) {
            (true, false) => exact(self.cost),
            (true, true) => format!("{} or more", exact(self.cost)),
            (false, true) => "Not known".into(),
            (false, false) => "Free".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Usage {
    /// The last question's; `None` before the first, and for one stopped
    /// before its price came.
    pub last: Option<Sum>,
    pub all: Sum,
}

/// An amount as it was, to a hundredth of a cent: "$0.0113", "$1.20".
pub(crate) fn exact(dollars: f64) -> String {
    match dollars {
        d if d <= 0. => "$0".into(),
        d if d < 0.0001 => "less than $0.0001".into(),
        d if d < 1. => format!("${d:.4}"),
        d => format!("${d:.2}"),
    }
}

/// 41666 as "41,666".
fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Chat {
    /// A finished OpenRouter turn's tokens and cost, with a reply or not.
    pub(crate) fn add_cost(&mut self, spent: &Spent) {
        // (One that never went, or was refused, reports nothing.)
        if spent.tokens_in == 0 && spent.tokens_out == 0 && spent.cost.is_none() && !spent.unknown {
            return;
        }
        let mut last = Sum::default();
        last.add(spent);
        self.usage.last = Some(last);
        self.usage.all.add(spent);
    }

    /// An OpenRouter turn was stopped under way: its price never comes.
    pub(crate) fn cost_never_came(&mut self) {
        self.usage.last = None;
        self.usage.all.missing = true;
    }

    /// Another chat is shown: each keeps its own.
    pub(crate) fn usage_for(&mut self, id: Option<i64>) {
        let was = std::mem::take(&mut self.usage);
        if let Some(old) = self.current_chat {
            self.usages.insert(old, was);
        }
        self.usage = id.and_then(|id| self.usages.get(&id).cloned()).unwrap_or_default();
    }

    /// Whether there's something for the button to show.
    fn has_usage(&self) -> bool {
        self.usage != Usage::default() || self.live_purse.is_some()
    }
}

pub(crate) const BUTTON: &str = "Usage";
const SINCE: &str = "Counted since Limaci was opened, from what OpenRouter reports. A token is a short piece of a word.";

/// The button: the line's own words, a little stronger under the pointer.
pub(crate) fn button(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    ws.chat.read(cx).has_usage().then(|| {
        div()
            .id("ai-usage")
            .debug_selector(|| "ai-usage".into())
            .role(Role::Button)
            .aria_label("Tokens and cost of this chat")
            .flex_none()
            .cursor_control()
            .hover(|d| d.text_color(color::foreground()))
            .map(|d| crate::agent_click::control(d, cx))
            .child(BUTTON)
            .on_click(cx.listener(|ws, ev: &ClickEvent, _, cx| {
                let open = ws.ai_header.usage_menu.take().is_some();
                ws.ai_header.history = None;
                ws.ai_header.models_menu = None;
                ws.ai_header.usage_menu = (!open).then(|| ev.position());
                cx.notify();
            }))
            .into_any_element()
    })
}

/// The rows as drawn: what it is, the last question's, the whole chat's.
pub(crate) fn rows(u: &Usage) -> [[String; 3]; 3] {
    let last = |f: &dyn Fn(&Sum) -> String| u.last.as_ref().map_or_else(|| "\u{2013}".to_string(), f);
    [
        ["Input tokens".into(), last(&|s| count(s.tokens_in)), count(u.all.tokens_in)],
        ["Output tokens".into(), last(&|s| count(s.tokens_out)), count(u.all.tokens_out)],
        ["Cost".into(), last(&Sum::cost_words), u.all.cost_words()],
    ]
}

/// What the button opens.
pub(crate) fn card(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let chat = ws.chat.read(cx);
    let live = chat.live_purse.as_ref().map(|p| p.so_far());
    let quiet = || div().text_color(color::muted_foreground());
    let line = |cells: [String; 3], head: bool| {
        let [what, last, all] = cells;
        let number = |s: String| div().w(px(96.)).flex_none().text_right().when(head, |d| d.text_color(color::muted_foreground())).child(s);
        div().flex().gap(px(8.)).child(quiet().flex_1().min_w_0().child(what)).child(number(last)).child(number(all))
    };
    Popover::new("ai-usage-card")
        .debug_selector(|| "ai-usage-card".into())
        .on_dismiss(cx.listener(|ws, _: &(), _, cx| {
            ws.ai_header.usage_menu = None;
            cx.notify();
        }))
        .child(
            div()
                .w(px(320.))
                .px(px(10.))
                .py(px(8.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_size(px(shape::ui_small()))
                .text_color(color::foreground())
                .child(line([String::new(), "Last question".into(), "This chat".into()], true))
                .children(rows(&chat.usage).map(|r| line(r, false)))
                .children(live.map(|words| div().debug_selector(|| "live-cost".into()).child(words)))
                .child(quiet().text_size(px(shape::ui_caption())).child(SINCE)),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "chat_usage_tests.rs"]
mod tests;
