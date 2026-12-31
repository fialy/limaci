//! The line under a finished answer (Copy, and the grey words of its
//! steps) is hidden while you read (the owner's pick, 2026-12-30): its room is
//! always there, so nothing moves. It comes back while the pointer is on
//! the answer or the line, and when Tab reaches it. It stays where there's
//! something to see or to take back (`stays`). Only seen through: hidden,
//! it can still be reached.

use crate::app::Workspace;
use crate::design::motion;
use crate::step_pill::Turn;
use gpui::*;
#[cfg(test)]
use gpui::prelude::FluentBuilder as _;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const IN: Duration = Duration::from_millis(150);
const OUT: Duration = Duration::from_millis(250);
/// An answer that comes under a still pointer (the chat scrolls) waits this
/// long, so those only passing don't light.
const REST: Duration = Duration::from_millis(300);

/// A line on its way to be seen or hidden, or there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fade {
    shown: bool,
    from: f32,
    since: Instant,
}

impl Fade {
    fn seen(&self, now: Instant) -> f32 {
        let (to, over) = if self.shown { (1., IN) } else { (0., OUT) };
        let t = now.saturating_duration_since(self.since).as_secs_f32() / over.as_secs_f32();
        if t >= 1. { to } else { self.from + (to - self.from) * motion::ease_out(t) }
    }
}

/// This window's own part of it. An answer goes by the line of its last
/// piece.
#[derive(Default)]
pub(crate) struct Quiet {
    /// The answer the pointer is on.
    pointed: Cell<Option<usize>>,
    /// One that came under a still pointer, until it counts.
    waiting: RefCell<Option<(usize, Task<()>)>>,
    fades: RefCell<HashMap<usize, Fade>>,
}

impl Quiet {
    /// Another chat is shown.
    pub fn clear(&self) {
        self.pointed.set(None);
        self.waiting.take();
        self.fades.borrow_mut().clear();
    }

    /// How much of answer `i`'s line is seen now, when it should be
    /// `shown`; and whether that's still changing. One not seen before is
    /// there, or not, at once.
    fn seen(&self, i: usize, shown: bool, now: Instant, still: bool) -> (f32, bool) {
        let mut fades = self.fades.borrow_mut();
        let rest = Fade { shown, from: if shown { 1. } else { 0. }, since: now };
        let f = fades.entry(i).or_insert(rest);
        if still {
            *f = rest;
        } else if f.shown != shown {
            *f = Fade { shown, from: f.seen(now), since: now };
        }
        let seen = f.seen(now);
        (seen, seen != if shown { 1. } else { 0. })
    }
}

/// The line stays while there's more in it than a finished answer's quiet
/// facts: a note was changed (undone or not), a step didn't work or was
/// stopped, the turn still runs, or its list is open.
pub(crate) fn stays(t: &Turn, open: bool) -> bool {
    t.running || open || !t.steps.is_empty() && t.stopped || t.steps.iter().any(|s| s.failed || s.missed || s.journal.is_some() || crate::step_pill::changes_a_note(s))
}

/// Answer `i`'s line, its Copy with it: faded in or out as it should be
/// now. `stays`: whatever the pointer does.
pub(crate) fn drawn(ws: &Workspace, i: usize, stays: bool, line: AnyElement, window: &Window, cx: &App) -> AnyElement {
    let quiet = &ws.step_pill.quiet;
    let shown = stays || ws.copied_reply == Some(i) || quiet.pointed.get() == Some(i);
    let (seen, going) = quiet.seen(i, shown, cx.background_executor().now(), motion::ai_panel_still(cx));
    if going {
        window.request_animation_frame();
    }
    #[cfg(test)]
    let line = div().child(line).child(div().absolute().size_0().when(seen == 0., |d| d.debug_selector(move || format!("agent-line-hidden-{i}"))));
    div().opacity(seen).child(line).into_any_element()
}

/// Whether Tab is on the line of turn `t`: it's seen then.
pub(crate) fn has_keys(ws: &Workspace, t: &Turn, window: &Window) -> bool {
    t.key().is_some_and(|k| ws.edit_fold_focus.borrow().get(&k).is_some_and(|f| f.is_focused(window)))
}

/// Over answer `i` and its line: whether the pointer is on them.
pub(crate) fn watch(i: usize, cx: &Context<Workspace>) -> impl IntoElement + use<> {
    let ws = cx.entity().downgrade();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, cx| {
            // As it's drawn: the chat may have moved under the pointer.
            let on = hitbox.is_hovered(window);
            // After a key nothing counts as pointed at, though the pointer is
            // where it was: as it is.
            let keys = window.last_input_was_keyboard();
            let me = ws.clone();
            let _ = ws.update(cx, |ws, cx| {
                let quiet = &ws.step_pill.quiet;
                let waits = quiet.waiting.borrow().as_ref().is_some_and(|w| w.0 == i);
                match (on, quiet.pointed.get() == Some(i)) {
                    _ if keys => {}
                    (true, false) if !waits => {
                        let timer = cx.background_executor().timer(REST);
                        let task = cx.spawn(async move |_, cx| {
                            timer.await;
                            let _ = me.update(cx, |ws, cx| ws.pointed_at_answer(i, true, cx));
                        });
                        *quiet.waiting.borrow_mut() = Some((i, task));
                    }
                    (false, true) => {
                        // (Not in the middle of a draw.)
                        cx.defer(move |cx| {
                            let _ = me.update(cx, |ws, cx| ws.pointed_at_answer(i, false, cx));
                        });
                    }
                    (false, false) if waits => *quiet.waiting.borrow_mut() = None,
                    _ => {}
                }
            });
            // The pointer itself moved: at once.
            let (from, ws) = (window.mouse_position(), ws.clone());
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && ev.position != from {
                    let on = hitbox.is_hovered(window);
                    let _ = ws.update(cx, |ws, cx| ws.pointed_at_answer(i, on, cx));
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

impl Workspace {
    /// The pointer is on answer `i`, or it isn't.
    fn pointed_at_answer(&mut self, i: usize, on: bool, cx: &mut Context<Self>) {
        let quiet = &self.step_pill.quiet;
        // Decided now: nothing to wait for.
        if quiet.waiting.borrow().as_ref().is_some_and(|w| w.0 == i) {
            quiet.waiting.take();
        }
        if on == (quiet.pointed.get() == Some(i)) {
            return;
        }
        quiet.pointed.set(on.then_some(i));
        cx.notify();
    }
}

#[cfg(test)]
#[path = "quiet_line_tests.rs"]
mod tests;
