//! The floating outline: a small stack of quiet lines in a note's right
//! margin, halfway down it, one per heading, longer for a bigger one, the
//! one you're reading at darker (the owner's look, 2026-12-29). It stays
//! put while the note scrolls. Resting the pointer on it opens a card
//! with the headings' words; a click there goes to one.
//!
//! The headings are the right panel's and the `[[` popup's
//! (`wikilink::Outline`): every heading block, in order. The current one
//! goes by the scroll here (the right panel's goes by the caret). Lines
//! and card are the editor's own children, not `deferred`: whatever opens
//! over the note covers them.

use super::Editor;
use crate::design::menu::{self, SUBMENU_DELAY};
use crate::design::{alpha, color, motion, scroll, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::{Block, BlockId, BlockKind};
use std::ops::Range;

/// The find box's corner, from the note's top: lines and card stay under
/// it while it's open (halfway down a short pane would be behind it).
const UNDER_FIND: f32 = 48.;
/// From the note's right edge: clear of the scrollbar's strip (12pt), and
/// with the longest line still inside the text's 32pt margin.
const RIGHT: f32 = 14.;
/// Room beside, above and below the lines that counts as on them, and the
/// whole's width: more than such small lines need, still in the margin.
const PAD: f32 = 2.;
const PAD_Y: f32 = 6.;
const HIT_W: f32 = 20.;
/// The lines' lengths, the biggest heading's first, and their thickness.
const LINES: [f32; 3] = [12., 9., 6.];
const THICK: f32 = 1.5;
/// From one line to the next, and the least when there are many.
const PITCH: f32 = 12.;
const MIN_PITCH: f32 = 6.;
/// The most of the note's height the lines take (and never more than the
/// card covers).
const SHARE: f32 = 0.5;
/// A smaller pane has no outline.
const MIN_W: f32 = 240.;
const MIN_H: f32 = 160.;
/// The card's width, its distance from the note's edges, and its tallest.
const CARD_W: f32 = 260.;
const CARD_EDGE: f32 = 10.;
const CARD_H: f32 = 420.;
/// How far a table's "+ column" bar reaches into the margin.
const TABLE_BAR: f32 = 16.;
const LEVEL_INDENT: f32 = 12.;
/// A heading this far down the view is the one being read (a jump puts it
/// at 48).
const READ_AT: f32 = 80.;

#[derive(Default)]
pub(super) struct State {
    /// The pointer is on the lines, or on the card.
    over: bool,
    /// The card shows.
    open: bool,
    /// The rest before it opens or closes.
    task: Option<Task<()>>,
    scroll: ScrollHandle,
    /// The heading just gone to stays the current one until the note
    /// scrolls: near the note's end it can't come up to `READ_AT`. With
    /// the list's place once that frame is laid out.
    gone_to: Option<(BlockId, Option<ListOffset>)>,
    /// The bright one, as the last layout had it (`floating_settle`).
    now: Option<BlockId>,
}

/// A heading: its block, that block's place in the note, and its level
/// under the note's biggest (0: as big as they come here).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Heading {
    id: BlockId,
    at: usize,
    depth: u8,
}

fn headings(blocks: &[Block]) -> Vec<Heading> {
    let mut all: Vec<Heading> = blocks
        .iter()
        .enumerate()
        .filter_map(|(at, b)| match b.kind {
            BlockKind::Heading { level } => Some(Heading { id: b.id, at, depth: level }),
            _ => None,
        })
        .collect();
    let biggest = all.iter().map(|h| h.depth).min().unwrap_or(0);
    all.iter_mut().for_each(|h| h.depth -= biggest);
    all
}

/// How far down the view a heading counts as reached. Over the last
/// screen of scrolling it moves down to the view's end, so the headings
/// there, which can't come to the top, each get their turn. `None` when
/// the note doesn't scroll.
fn read_line(view: f32, offset: f32, max: f32) -> Option<f32> {
    if max < 0.5 {
        return None;
    }
    let left = (max - offset).max(0.);
    let t = 1. - (left / view.min(max)).min(1.);
    Some(READ_AT + (view - READ_AT).max(0.) * t)
}

/// A line's colour: the muted text's, fainter but for the current one's.
fn ink(current: bool) -> Hsla {
    alpha(color::muted_foreground(), if current { 0.95 } else { 0.3 })
}

/// Down to a half point: a whole pixel on a Retina screen, so the thin
/// lines are drawn sharp.
fn half(v: f32) -> f32 {
    (v * 2.).floor() / 2.
}

/// Where `tall` goes with its middle at `middle`, kept between `from` and
/// `to` (the top, if it can't be both).
fn around(middle: f32, tall: f32, from: f32, to: f32) -> f32 {
    half((middle - tall / 2.).min(to - tall).max(from))
}

/// The lines that fit in `room` for `n` headings: how far apart, and
/// which. Closer together first; then only those around `current`.
fn fit(n: usize, current: usize, room: f32) -> (f32, Range<usize>) {
    if n < 2 {
        return (PITCH, 0..n);
    }
    let pitch = half((room / n as f32).clamp(MIN_PITCH, PITCH));
    let shown = ((room / pitch) as usize).clamp(1, n);
    let from = current.saturating_sub(shown / 2).min(n - shown);
    (pitch, from..from + shown)
}

impl Editor {
    /// The heading being read, by its place in `all` (not empty): the one
    /// just gone to, else the last one the scroll has reached, else the
    /// first. A note that doesn't scroll: the one the caret is under.
    /// Right only after a layout: a row just edited has no place before.
    fn heading_read(&self, all: &[Heading]) -> usize {
        let top = self.list.logical_scroll_top();
        if let Some((id, _)) = self.floating.gone_to
            && let Some(i) = all.iter().position(|h| h.id == id)
        {
            return i;
        }
        let view = self.list.viewport_bounds();
        let offset = -f32::from(self.list.scroll_px_offset_for_scrollbar().y);
        let max = f32::from(self.list.max_offset_for_scrollbar().y);
        let reached = match read_line(view.size.height.into(), offset, max) {
            // Rows are blocks shifted by one (the title is row 0).
            Some(line) => {
                let at_or_above = |row: usize| self.list.bounds_for_item(row).is_some_and(|b| f32::from(b.top() - view.top()) <= line);
                all.iter().take_while(|h| h.at + 1 < top.item_ix || at_or_above(h.at + 1)).count()
            }
            None => {
                // A table's cell: the table's place.
                let caret = self.core.sel.and_then(|s| self.block_text(s.caret.block)).map(|(i, _)| i);
                caret.map_or(0, |c| all.iter().take_while(|h| h.at <= c).count())
            }
        };
        reached.saturating_sub(1)
    }

    /// The heading drawn bright, by its place in `all`.
    fn heading_now(&self, all: &[Heading]) -> usize {
        let was = self.floating.now.and_then(|id| all.iter().position(|h| h.id == id));
        was.unwrap_or_else(|| self.heading_read(all))
    }

    /// After a frame's layout: which heading is read now, and one more
    /// frame if that's not the one just drawn.
    fn floating_settle(&mut self, window: &mut Window) {
        let place = self.list.logical_scroll_top();
        let scrolls = self.list.max_offset_for_scrollbar().y >= px(0.5);
        self.floating.gone_to = self.floating.gone_to.filter(|(_, at)| scrolls && at.is_none_or(|at| at == place)).map(|(id, _)| (id, Some(place)));
        let all = headings(&self.core.doc.blocks);
        if all.is_empty() {
            return;
        }
        let now = Some(all[self.heading_read(&all)].id);
        if self.floating.now != now {
            self.floating.now = now;
            window.request_animation_frame();
        }
    }

    /// Whether a table's "+ column" bar can be behind the lines: a table
    /// as wide as the note goes, between `from` and `to` down the view.
    /// The bar is the table's then, and the lines are only looked at.
    fn table_behind(&self, from: f32, to: f32, view: Bounds<Pixels>) -> bool {
        if self.read_only || !self.full_width && f32::from(view.size.width) >= super::ROW_MAX_W + 2. * TABLE_BAR {
            return false;
        }
        let first = self.list.logical_scroll_top().item_ix;
        (first..=self.core.doc.blocks.len())
            .map_while(|row| self.list.bounds_for_item(row).map(|b| (row, f32::from(b.top() - view.top()), f32::from(b.bottom() - view.top()))))
            .take_while(|(_, top, _)| *top < to)
            .any(|(row, _, bottom)| bottom > from && row > 0 && matches!(self.core.doc.blocks[row - 1].kind, BlockKind::Table(_)))
    }

    /// The pointer came onto the outline or left it: after a rest there,
    /// the card opens or closes.
    fn floating_over(&mut self, over: bool, cx: &mut Context<Self>) {
        if self.floating.over == over {
            return;
        }
        self.floating.over = over;
        self.floating.task = (self.floating.open != over).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SUBMENU_DELAY).await;
                let _ = this.update(cx, |ed, cx| ed.floating_open(over, cx));
            })
        });
    }

    fn floating_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.floating.task = None;
        if self.floating.open == open {
            return;
        }
        self.floating.open = open;
        let all = headings(&self.core.doc.blocks);
        if open && !all.is_empty() {
            self.floating.scroll = ScrollHandle::new();
            self.floating.scroll.scroll_to_item(self.heading_now(&all));
        }
        cx.notify();
    }

    /// The caret to heading `id`'s start, in view, and the keys in the
    /// note, as from the right panel's outline.
    fn floating_go(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.core.doc.blocks.iter().position(|b| b.id == id) else { return };
        self.reveal_block(i, cx);
        self.floating.gone_to = Some((id, None));
        window.focus(&self.focus, cx);
    }

    /// Follows the pointer over the element it fills.
    fn floating_watch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity();
        let open = self.floating.open;
        canvas(
            |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let (on, zone) = (me.clone(), hitbox.clone());
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    // Held down, it's a drag: of the card's scrollbar (it
                    // stays), or of a selection (it doesn't open).
                    if phase != DispatchPhase::Capture || open && ev.pressed_button.is_some() {
                        return;
                    }
                    let over = ev.pressed_button.is_none() && zone.is_hovered(window);
                    on.update(cx, |ed, cx| ed.floating_over(over, cx));
                });
                // A press beside the card closes it at once (the press is
                // still the note's).
                let (on, zone) = (me.clone(), hitbox.clone());
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    if open && phase == DispatchPhase::Capture && !zone.is_hovered(window) {
                        on.update(cx, |ed, cx| {
                            ed.floating.over = false;
                            ed.floating_open(false, cx);
                        });
                    }
                });
                let on = me.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        on.update(cx, |ed, cx| ed.floating_over(false, cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The lines, and the card while it's open. A note's own editor only.
    pub(super) fn floating_outline(&mut self, view: Option<Bounds<Pixels>>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = view.filter(|v| self.note_view && f32::from(v.size.width) >= MIN_W && f32::from(v.size.height) >= MIN_H);
        let all = if view.is_some() { headings(&self.core.doc.blocks) } else { Vec::new() };
        let Some(view) = view.filter(|_| !all.is_empty()) else {
            // Nothing for the pointer to leave: closed, for when it's back.
            (self.floating.over, self.floating.open, self.floating.task) = (false, false, None);
            return Vec::new();
        };
        let now = self.heading_now(&all);
        let top = if self.find.is_some() { UNDER_FIND } else { CARD_EDGE };
        let (lines, middle) = self.floating_lines(&all, now, top, view, cx);
        let mut out = vec![lines];
        if self.floating.open {
            out.push(self.floating_card(&all, now, middle, top, view, cx));
        }
        out
    }

    /// The lines, halfway down the note but not above `top`, and where
    /// their middle is.
    fn floating_lines(&mut self, all: &[Heading], now: usize, top: f32, view: Bounds<Pixels>, cx: &mut Context<Self>) -> (AnyElement, f32) {
        let h = f32::from(view.size.height);
        let (pitch, shown) = fit(all.len(), now, (h * SHARE).min(CARD_H - 2. * PITCH));
        let tall = pitch * shown.len() as f32 + 2. * PAD_Y;
        let from = around(h / 2., tall, top, h - CARD_EDGE);
        let free = !self.table_behind(from, from + tall, view);
        if !free && !self.floating.open {
            (self.floating.over, self.floating.task) = (false, None);
        }
        let me = cx.entity();
        let lines = shown.map(|i| {
            let line = div()
                .debug_selector(move || format!("floating-outline-line-{i}"))
                .w(px(LINES[(all[i].depth as usize).min(LINES.len() - 1)]))
                .h(px(THICK))
                .rounded(px(THICK / 2.))
                .bg(ink(i == now));
            div().h(px(pitch)).pt(px(half((pitch - THICK) / 2.))).flex().justify_end().child(line)
        });
        let lines = div()
            .id("floating-outline")
            .debug_selector(|| "floating-outline".into())
            .absolute()
            .top(px(from))
            .right(px(RIGHT - PAD))
            .w(px(HIT_W))
            .py(px(PAD_Y))
            .px(px(PAD))
            .flex()
            .flex_col()
            .children(lines)
            // Painted after the list, so after its layout.
            .child(canvas(|_, _, _| {}, move |_, _, window, cx| me.update(cx, |ed, _| ed.floating_settle(window))).absolute().size_0())
            .when(free, |d| {
                // A press opens the card at once, and isn't the note's.
                d.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|ed, _, _, cx| {
                        cx.stop_propagation();
                        ed.floating.over = true;
                        ed.floating_open(true, cx);
                    }),
                )
            })
            .when(free && !self.floating.open, |d| d.child(self.floating_watch(cx)));
        (lines.into_any_element(), from + tall / 2.)
    }

    /// The card, its middle at the lines' (`middle`) as far as the note
    /// has room under `top`. It covers the lines whole, so the pointer
    /// that opened it is on it.
    fn floating_card(&self, all: &[Heading], now: usize, middle: f32, top: f32, view: Bounds<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let (w, h) = (f32::from(view.size.width), f32::from(view.size.height));
        let pad = 2. * shape::menu_pad();
        let rows_h = (all.len() as f32 * shape::menu_row_h()).min(CARD_H).min(h - CARD_EDGE - top - pad);
        let from = around(middle, rows_h + pad, top, h - CARD_EDGE);
        let rows = all.iter().enumerate().map(|(i, &Heading { id, at, depth })| {
            let words = self.core.doc.blocks[at].text.text.trim();
            let words: SharedString = if words.is_empty() { "Untitled heading".into() } else { words.to_string().into() };
            menu::row_look(div().id(("floating-outline-row", i)), i == now)
                .debug_selector(move || format!("floating-outline-row-{i}"))
                .pl(px(shape::menu_row_px() + LEVEL_INDENT * f32::from(depth)))
                .cursor_pointer()
                .when(i != now, |d| d.text_color(color::muted_foreground()).hover(|s| s.bg(color::accent())))
                .child(div().min_w_0().truncate().child(words))
                .on_click(cx.listener(move |ed, _, window, cx| ed.floating_go(id, window, cx)))
        });
        let card = menu::ground(div().id("floating-outline-card"))
            .debug_selector(|| "floating-outline-card".into())
            .absolute()
            .top(px(from))
            .right(px(CARD_EDGE))
            .w(px(CARD_W.min(w - 2. * CARD_EDGE)))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("floating-outline-rows")
                    .h(px(rows_h))
                    .overflow_y_scroll()
                    .track_scroll(&self.floating.scroll)
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .child(scroll::bar("floating-outline-bar", self.floating.scroll.clone()).always())
            .child(self.floating_watch(cx));
        motion::fade_in(card, "floating-outline-fade")
    }

    /// The headings' levels under the biggest, and the current one's place.
    #[cfg(test)]
    pub(crate) fn floating_shown(&self) -> Option<(Vec<u8>, usize)> {
        let all = headings(&self.core.doc.blocks);
        (!all.is_empty()).then(|| (all.iter().map(|h| h.depth).collect(), self.heading_now(&all)))
    }
}

#[cfg(test)]
#[path = "floating_outline_tests.rs"]
mod tests;
