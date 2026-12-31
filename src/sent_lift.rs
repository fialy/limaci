//! A sent message on its way to its place in the AI panel ("From under",
//! the owner's choice, 2026-12-27; an exception to "things only fade",
//! `design::motion`): the bubble, as it will be, comes out from behind the
//! message field and rises straight up to the top of the room.
//!
//! What rises is a copy, drawn between the transcript and the composer from
//! the window's own frames. The real bubble is in its place from the first
//! frame, unseen until the copy is there, so the copy always knows where
//! it's going. The older chat fades out where it was; what's under the
//! message fades in after it.
//!
//! Only for a message sent from this window's field. Another size of the
//! window or the panel, Stop, another chat or a closed panel ends it at
//! once, with the bubble there. Frames are asked for only while it rises.
//! None of it when `motion::ai_panel_still`.

use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::design::{color, motion, shape};
use crate::editor::text::{RichTextElement, new_cache};
use crate::sent_prompt::{self, FoldText, PAD_X, PAD_Y, RADIUS};
use crate::tree_drag::Area;
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::{BlockId, RichText};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(crate) const FLIGHT: Duration = Duration::from_millis(500);
/// It starts with its top this far under the composer's, and nothing of it
/// is drawn lower than that: all of it is behind the box, a long one too.
const UNDER: f32 = 16.;

/// What was there when the message was sent.
pub(crate) struct Start {
    /// How far down the transcript was, when there was an older chat.
    old: Option<Pixels>,
}

impl Start {
    pub fn to(self, line: usize) -> Flight {
        Flight { from: self, line, started: Cell::new(None), size: Cell::new(None) }
    }
}

pub(crate) struct Flight {
    from: Start,
    /// The message's line.
    line: usize,
    /// Its first frame.
    started: Cell<Option<Instant>>,
    /// The panel's width and the window's size then.
    size: Cell<Option<(f32, Size<Pixels>)>>,
}

impl Workspace {
    /// The chat as it is, before the message is in it. None: nothing will
    /// rise.
    pub(crate) fn lift_from(&self, cx: &App) -> Option<Start> {
        if motion::ai_panel_still(cx) || !self.fit().ai {
            return None;
        }
        Some(Start { old: (!self.chat.read(cx).agent_log.is_empty()).then(|| self.agent_scroll.offset().y) })
    }
}

/// This frame of the lift; none when there's none, or it's over.
pub(crate) fn now(ws: &Workspace, log: &[Line], width: f32, window: &Window, cx: &App) -> Option<Lift> {
    let flight = ws.sent.flight.borrow().clone()?;
    let at = cx.background_executor().now();
    let started = flight.started.get().unwrap_or(at);
    flight.started.set(Some(started));
    let size = (width, window.viewport_size());
    let first = flight.size.get().unwrap_or(size);
    flight.size.set(Some(first));
    let t = at.saturating_duration_since(started);
    match log.get(flight.line) {
        Some(Line::User(text)) if t < FLIGHT && size == first && !motion::ai_panel_still(cx) => {
            let (text, quotes) = ws.chat.read(cx).quoted(flight.line, text).map_or_else(|| (text.clone(), Vec::new()), |q| (q.seen.clone(), q.quotes.clone()));
            Some(Lift { text, quotes, flight, t })
        }
        _ => {
            ws.sent.land();
            None
        }
    }
}

/// How much of something is there, `t` into the lift: from `lag` on, over
/// `over`.
fn part(t: Duration, lag: Duration, over: Duration) -> f32 {
    motion::ease_out(t.saturating_sub(lag).as_secs_f32() / over.as_secs_f32())
}

/// cubic-bezier(.3, .7, .2, 1), as CSS has it.
pub(crate) fn glide(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    let curve = |a: f32, b: f32, s: f32| 3. * a * s * (1. - s).powi(2) + 3. * b * s * s * (1. - s) + s.powi(3);
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..20 {
        let mid = (lo + hi) / 2.;
        if curve(0.3, 0.2, mid) < x { lo = mid } else { hi = mid }
    }
    if x <= 0. || x >= 1. { x } else { curve(0.7, 1., (lo + hi) / 2.) }
}

/// One frame of a lift.
pub(crate) struct Lift {
    flight: Rc<Flight>,
    text: String,
    quotes: Vec<crate::ask_quote::Quote>,
    t: Duration,
}

impl Lift {
    pub fn line(&self) -> usize {
        self.flight.line
    }

    /// How much of the older chat is still seen, and where it was.
    fn old(&self) -> Option<(f32, Pixels)> {
        self.flight.from.old.filter(|_| self.t < motion::pop()).map(|y| (1. - part(self.t, Duration::ZERO, motion::pop()), y))
    }

    /// How much of the new turn is: all that's under the message comes
    /// once the older chat is gone (as late in an empty one, so it's never
    /// there long before the message).
    pub fn turn_seen(&self) -> f32 {
        part(self.t, motion::pop(), motion::pop())
    }

    /// Its top now, from behind the composer (its top at `box_top`) to
    /// its place.
    fn top(&self, box_top: Pixels, to: Pixels) -> Pixels {
        let from = box_top + px(UNDER);
        from + (to - from) * glide(self.t.as_secs_f32() / FLIGHT.as_secs_f32())
    }

    /// The bubble, as it is in its place (`agent_panel::user_bubble`).
    fn copy(&self, to: Size<Pixels>) -> AnyElement {
        let text = RichTextElement {
            id: BlockId(0),
            text: RichText::plain(&self.text),
            spec: sent_prompt::bubble_spec(),
            cache: new_cache(),
            caret: None,
            selection: None,
            show_caret: false,
            caret_at_row_end: false,
            placeholder: None,
            placeholder_color: color::placeholder(),
            marked: None,
            nowrap: false,
            fit: false,
            selection_color: None,
            caret_color: None,
            misspelled: vec![],
            block_caret: false,
            search_hits: vec![],
        };
        let body = div().w_full().py(px(crate::editor::render::plain_margin())).child(text).into_any_element();
        // Over the older chat as it goes: not see-through, in any theme.
        let fill = sent_prompt::bubble_fill();
        div()
            .debug_selector(|| "sent-lift".into())
            .w(to.width)
            .h(to.height)
            .px(px(PAD_X))
            .py(px(PAD_Y))
            .rounded(px(RADIUS))
            .bg(fill)
            .when(!self.quotes.is_empty(), |d| d.child(crate::ask_quote::in_bubble(&self.quotes)))
            .child(FoldText::new(&self.text, body, sent_prompt::foot(false).into_any_element(), false, fill))
            .into_any_element()
    }
}

/// The composer, and behind it the message on its way, if there's one.
pub(crate) fn behind(composer: AnyElement, lift: Option<Lift>, ws: &Workspace) -> Behind {
    let bubble = lift.as_ref().map(|l| ws.sent.bubble(l.line()));
    Behind { composer, card: ws.sent.composer.clone(), rising: lift.zip(bubble) }
}

/// Laid out as the composer is. Its place is known only once it's placed,
/// and the message comes from there: so it's placed first and drawn last.
/// (Emptied by then: the box as it is while the message rises.)
pub(crate) struct Behind {
    composer: AnyElement,
    /// Its card, inside the 1pt border.
    card: Area,
    rising: Option<(Lift, Area)>,
}

/// The copy, what of it may show, and the composer's card.
pub(crate) struct Rising {
    copy: AnyElement,
    seen: Bounds<Pixels>,
    card: Bounds<Pixels>,
}

impl Element for Behind {
    type RequestLayoutState = ();
    type PrepaintState = Option<Rising>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.composer.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Option<Rising> {
        self.composer.prepaint(window, cx);
        let (lift, bubble) = self.rising.as_ref()?;
        window.request_animation_frame();
        let (card, to) = (self.card.get()?.dilate(px(1.)), bubble.get()?);
        let top = lift.top(card.top(), to.top());
        let seen = seen(to, top, card.top());
        let mut copy = lift.copy(to.size);
        let room = size(AvailableSpace::Definite(to.size.width), AvailableSpace::Definite(to.size.height));
        window.with_content_mask(Some(ContentMask { bounds: seen }), |window| copy.prepaint_as_root(point(to.left(), top), room, window, cx));
        Some(Rising { copy, seen, card })
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), rising: &mut Option<Rising>, window: &mut Window, cx: &mut App) {
        if let Some(Rising { copy, seen, card }) = rising {
            window.with_content_mask(Some(ContentMask { bounds: *seen }), |window| copy.paint(window, cx));
            // The card may be see-through (a theme's): nothing shines through.
            window.paint_quad(fill(*card, color::agent_surface()).corner_radii(px(shape::composer_r())));
        }
        self.composer.paint(window, cx);
    }
}

/// What may show of the message with its top at `top`: down to `UNDER`
/// below the composer's.
fn seen(to: Bounds<Pixels>, top: Pixels, box_top: Pixels) -> Bounds<Pixels> {
    let end = (box_top + px(UNDER)).max(top);
    Bounds::from_corners(point(to.left(), top), point(to.right(), end))
}

/// What's above the last turn: at the start of a lift, drawn where it was
/// when the message was sent, going. (It's laid out where it belongs, out
/// of view above the room.)
pub(crate) fn above(chat: Div, lift: Option<&Lift>, scroll: &ScrollHandle) -> Above {
    let old = lift.and_then(Lift::old);
    let chat = chat.when_some(old, |d, (seen, _)| d.opacity(seen)).into_any_element();
    Above { chat, was: old.map(|o| o.1), scroll: scroll.clone() }
}

pub(crate) struct Above {
    chat: AnyElement,
    was: Option<Pixels>,
    scroll: ScrollHandle,
}

impl Element for Above {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.chat.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let by = self.was.map_or(px(0.), |y| y - self.scroll.offset().y);
        window.with_element_offset(point(px(0.), by), |window| self.chat.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.chat.paint(window, cx);
    }
}

#[cfg(test)]
#[path = "sent_lift_tests.rs"]
mod tests;
