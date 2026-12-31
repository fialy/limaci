//! How tall the AI panel's message field is (the owner, 2026-12-31): one
//! line, with the keys or without, and as many as its text has, up to ten,
//! then it scrolls. It glides from one height to the next in `GLIDE`, at
//! once under Reduce Motion. Drawing only: the text is `TextField`'s, the
//! box `agent_panel::composer_field`'s.

use crate::app::Workspace;
use crate::design::motion;
use crate::tree_drag::Area;
use gpui::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

pub(crate) const LINE: f32 = 20.;
pub(crate) const MOST: usize = 10;
pub(crate) const GLIDE: Duration = Duration::from_millis(160);
/// The box, what's attached in it included, takes no more of the panel's
/// height than this.
const SHARE: f32 = 0.45;

/// The lines shown for `rows` of text: `room` is how many the panel has
/// height for.
pub(crate) fn lines(rows: usize, room: usize) -> usize {
    rows.clamp(1, MOST).min(room.max(1))
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: Instant,
}

impl Glide {
    fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.since).as_secs_f32() / GLIDE.as_secs_f32();
        if t >= 1. { self.to } else { self.from + (self.to - self.from) * motion::ease_out(t) }
    }
}

#[derive(Default)]
pub(crate) struct FieldSize {
    glide: Cell<Option<Glide>>,
    /// As in the last frame.
    shown: Cell<Option<f32>>,
    /// The notice above the box (`chat_lines`) was there in the last frame.
    notice: Cell<bool>,
    /// The panel, as last drawn.
    pub panel: Area,
}

/// The field's height in this frame. The box moved the chat's foot: a chat
/// at its end stays there, one scrolled up stays where it's read.
pub(crate) fn frame(ws: &Workspace, window: &Window, cx: &mut Context<Workspace>) -> f32 {
    let s = &ws.sent.size;
    let field = ws.agent_field.read(cx);
    // The box without the field: its buttons, and what's attached.
    let room = s.panel.get().zip(ws.sent.composer.get()).zip(s.shown.get()).map_or(MOST, |((panel, card), shown)| {
        // (Measured inside its 1pt border.)
        let rest = f32::from(card.size.height) + 2. - shown;
        ((f32::from(panel.size.height) * SHARE - rest) / LINE).max(1.) as usize
    });
    let to = lines(field.rows(), room) as f32 * LINE;
    let now = cx.background_executor().now();
    let was = s.shown.get();
    let h = match (s.glide.get(), was) {
        // A message on its way comes out from behind the box as it will be.
        _ if motion::ai_panel_still(cx) || ws.sent.flight.borrow().is_some() => {
            s.glide.set(None);
            to
        }
        // The first frame: there.
        (_, None) => to,
        (Some(g), _) if g.to == to => g.at(now),
        (_, Some(was)) if was == to => to,
        (_, Some(was)) => {
            s.glide.set(Some(Glide { from: was, to, since: now }));
            was
        }
    };
    if h == to {
        s.glide.set(None);
    } else {
        window.request_animation_frame();
    }
    s.shown.set(Some(h));
    let notice = ws.chat.read(cx).also_gets().is_some();
    let moved = s.notice.replace(notice) != notice;
    if (was.is_some_and(|w| w != h) || was.is_some() && moved) && !ws.sent.held.get() && at_the_end(&ws.agent_scroll) {
        ws.agent_scroll.scroll_to_bottom();
    }
    ws.agent_field.update(cx, |f, _| f.show_height(h));
    h
}

/// At its very end, as last laid out.
fn at_the_end(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y + scroll.offset().y <= px(1.)
}

#[cfg(test)]
#[path = "field_size_tests.rs"]
mod tests;
