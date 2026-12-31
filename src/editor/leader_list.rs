//! What Vim's leader can take next: a small card at the note's bottom
//! right once Space (or a key after it) has had no other for `AFTER`, so
//! typing on never brings it up. Its rows are the leader table's
//! (`leader_next`). It takes no keys and no focus; how the sequence goes
//! on or ends is the state machine's (`core::editor::vim`), a click or the
//! keys going elsewhere ends it here.

use super::Editor;
use crate::design::{color, menu, motion, shape};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use learning_skills_core::editor::vim::{LeaderNext, leader_next};
use std::time::Duration;

/// The pause before the card shows.
pub(super) const AFTER: Duration = Duration::from_millis(200);

const ROW_H: f32 = 22.;
/// A column at its widest.
const COLUMN_W: f32 = 290.;
const KEYS_W: f32 = 30.;
/// From the note's right edge, as the badge; and above the badge, and
/// below the note's top.
const SIDE: f32 = 20.;
const ABOVE_BADGE: f32 = 40.;
const TOP: f32 = 8.;
/// Kept free around the cursor's line.
const CLEAR: f32 = 6.;

#[derive(Default)]
pub(super) struct LeaderList {
    shown: bool,
    /// Until the card shows. Each key starts it again.
    _wait: Option<Task<()>>,
    /// The cursor's line the card was last placed by.
    pub(super) line: Option<Bounds<Pixels>>,
}

/// Where the card goes, and how much of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fit {
    columns: usize,
    /// Rows in a column.
    rows: usize,
    at_top: bool,
}

fn height(rows: usize) -> f32 {
    rows as f32 * ROW_H + 2. * shape::menu_pad()
}

/// `n` keys in a view `view` high, the cursor's line from `line.0` to
/// `line.1` in it: at the bottom if that leaves the line free, else at the
/// top, else in two columns; as many rows as there's room for.
fn fit(n: usize, view: f32, line: Option<(f32, f32)>) -> Option<Fit> {
    let (over, under) = line.map_or((0., 0.), |(top, bottom)| (top - CLEAR, bottom + CLEAR));
    let below = view - ABOVE_BADGE - under.max(TOP);
    let above = over.min(view - ABOVE_BADGE) - TOP;
    for columns in [1, 2] {
        let rows = n.div_ceil(columns);
        for (room, at_top) in [(below, false), (above, true)] {
            if height(rows) <= room {
                return Some(Fit { columns, rows, at_top });
            }
        }
    }
    let rows = ((below.max(above) - 2. * shape::menu_pad()) / ROW_H).floor();
    (rows >= 1.).then_some(Fit { columns: 2, rows: rows as usize, at_top: above > below })
}

/// A key as the badge and Settings write it.
fn drawn(keys: &str) -> String {
    let keys: Vec<String> = keys.chars().map(|c| if c == ' ' { '\u{2423}' } else { c }.to_string()).collect();
    keys.join(" ")
}

fn words(n: &LeaderNext) -> String {
    match n.more {
        0 => n.first.title.to_string(),
        more => format!("{}, and {more} more", n.first.title),
    }
}

impl Editor {
    /// After a key: `was`, the leader was waiting before it.
    pub(super) fn leader_follow(&mut self, was: bool, cx: &mut Context<Self>) {
        if self.vim.leader_typed().is_none() {
            self.leader = LeaderList::default();
            return;
        }
        if was && self.leader.shown {
            return;
        }
        let wait = cx.spawn(async move |ed, cx| {
            cx.background_executor().timer(AFTER).await;
            let _ = ed.update(cx, |ed, cx| {
                ed.leader.shown = ed.vim.leader_typed().is_some();
                cx.notify();
            });
        });
        self.leader = LeaderList { _wait: Some(wait), ..Default::default() };
    }

    /// A click, or the keys gone elsewhere: the sequence is dropped, so
    /// the next letter here is never the end of one begun before.
    pub(crate) fn drop_leader(&mut self, cx: &mut Context<Self>) {
        if self.vim.cancel_leader() {
            self.leader = LeaderList::default();
            cx.notify();
        }
    }

    /// Before a frame: no sequence waits in a note without the keys.
    pub(super) fn leader_settle(&mut self, window: &Window) {
        if !self.focus.is_focused(window) {
            self.vim.cancel_leader();
        }
        if self.vim.leader_typed().is_none() {
            self.leader = LeaderList::default();
        }
    }

    /// After a frame: the line is elsewhere than the card was placed by (a
    /// scroll, a resize), so it's placed again.
    pub(super) fn leader_after_frame(&mut self, cx: &mut Context<Self>) {
        if self.leader.shown && self.vim_cursor_box() != self.leader.line {
            let me = cx.entity();
            cx.defer(move |cx| me.update(cx, |_, cx| cx.notify()));
        }
    }

    /// While the leader waits: a press anywhere in the window drops it, and
    /// does what it does.
    pub(super) fn leader_watch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.vim.leader_typed()?;
        let me = cx.entity();
        let watch = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        me.update(cx, |ed, cx| ed.drop_leader(cx));
                    }
                });
            },
        );
        Some(watch.absolute().size_0().into_any_element())
    }

    /// The card. `line`: where the cursor's line was last drawn.
    pub(super) fn leader_list(&self, view: Option<Bounds<Pixels>>, line: Option<Bounds<Pixels>>) -> Option<AnyElement> {
        if !self.leader.shown || self.read_only {
            return None;
        }
        let next = leader_next(self.vim.leader_typed()?);
        let v = view?;
        let from_top = |y: Pixels| f32::from(y - v.top());
        let line = line.filter(|l| l.bottom() > v.top() && l.top() < v.bottom()).map(|l| (from_top(l.top()), from_top(l.bottom())));
        let at = fit(next.len(), v.size.height.into(), line)?;
        let room = f32::from(v.size.width) - 2. * SIDE - 2. * shape::menu_pad();
        let w = COLUMN_W.min(room / at.columns as f32);
        if w < 2. * KEYS_W {
            return None;
        }
        let row = |n: &LeaderNext| {
            div()
                .h(px(ROW_H))
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_none().min_w(px(KEYS_W)).font_family(crate::fonts::mono()).child(drawn(n.keys)))
                .child(div().min_w_0().truncate().when(n.more > 0, |d| d.text_color(color::muted_foreground())).child(words(n)))
        };
        let columns = next.chunks(at.rows).take(at.columns).map(|c| div().w(px(w)).flex().flex_col().children(c.iter().map(row)));
        let card = menu::ground(div()).debug_selector(|| "leader-list".into()).occlude().flex().text_size(px(shape::ui_small())).children(columns);
        let place = if at.at_top {
            anchored().anchor(Anchor::TopRight).position(point(v.right() - px(SIDE), v.top() + px(TOP)))
        } else {
            anchored().anchor(Anchor::BottomRight).position(point(v.right() - px(SIDE), v.bottom() - px(ABOVE_BADGE)))
        };
        Some(deferred(place.child(motion::fade_in(card, "leader-list-fade"))).into_any_element())
    }

    /// Where the cursor's line is drawn.
    #[cfg(test)]
    pub(crate) fn cursor_line(&self) -> Option<Bounds<Pixels>> {
        self.vim_cursor_box()
    }

    /// The card's rows, if it shows.
    #[cfg(test)]
    pub(crate) fn leader_rows(&self) -> Option<Vec<(String, String)>> {
        let typed = self.vim.leader_typed().filter(|_| self.leader.shown)?;
        Some(leader_next(typed).iter().map(|n| (drawn(n.keys), words(n))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{ABOVE_BADGE, CLEAR, TOP, fit, height};

    /// Whatever the view and the line, the card is in the view, over the
    /// badge, and off the cursor's line.
    #[test]
    fn the_card_never_covers_the_cursors_line() {
        for view in [120., 200., 320., 480., 900.] {
            for n in [1, 3, 11, 13] {
                for top in (-10..view as i32).step_by(7) {
                    let (top, bottom) = (top as f32, top as f32 + 26.);
                    let Some(f) = fit(n, view, Some((top, bottom))) else {
                        assert!(view < 200., "{n} keys in {view}, the line at {top}");
                        continue;
                    };
                    let h = height(f.rows);
                    let (from, to) = if f.at_top { (TOP, TOP + h) } else { (view - ABOVE_BADGE - h, view - ABOVE_BADGE) };
                    assert!(from >= TOP - 0.01 && to <= view - ABOVE_BADGE + 0.01, "{f:?} in {view}");
                    assert!(to <= top - CLEAR + 0.01 || from >= bottom + CLEAR - 0.01, "{f:?} over {top}..{bottom} in {view}");
                    assert!(view < 480. || f.rows * f.columns >= n, "every key shows: {f:?} for {n} in {view}");
                }
            }
        }
        let f = fit(13, 900., None).unwrap();
        assert_eq!((f.columns, f.rows, f.at_top), (1, 13, false), "at the bottom, in one column, if it can");
    }
}
