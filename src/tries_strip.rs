//! What a recording and its tries look like, in a note
//! (`editor::tries_block`) and in the video window: one strip, "Tries",
//! their numbers, the waveform and the time, and while one records its
//! number in red, how loud it is, and "Recording try 2, 0:04". Both draw
//! it from here, so they stay the same (the owner, 2026-12-27).

use crate::design::{color, shape};
use crate::video_look::{self, loudness};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use learning_skills_core::BlockId;
use std::time::{Duration, Instant};

/// The waveform's height.
pub(crate) const WAVE_H: f32 = 28.;
/// Inside the ground it's on: at the sides, above and below; and the line
/// on top of that.
pub(crate) const PAD: (f32, f32) = (12., 10.);
pub(crate) const LINE: f32 = 3.;
/// Between its rows.
pub(crate) const GAP: f32 = 8.;
/// How long each bar of the live level stands for.
pub(crate) const PER_BAR: Duration = Duration::from_millis(100);
/// As many of those as the widest window shows, and more.
const BARS: usize = 1200;
/// The level sinks this much, at most, in this long.
const SINKS: (f32, f32) = (0.8, 0.05);

/// How loud a recording has been, since it began. Whoever draws it asks
/// (`hear`), as often as it likes: the bars are by time, not by asking.
#[derive(Default)]
pub(crate) struct Heard {
    since: Option<Instant>,
    asked: Option<Instant>,
    /// When the next bar begins.
    next: Option<Instant>,
    bars: Vec<f32>,
    now: Option<f32>,
}

/// It as it's drawn at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Live {
    /// How long it has recorded, in seconds: the recorder's own time.
    pub time: f32,
    /// How long it has been drawn as recording.
    pub since: Duration,
    /// 0 to 1, from the start.
    pub bars: Vec<f32>,
    /// Smoothed, for the ring; `None`: it can't be told.
    pub now: Option<f32>,
}

impl Heard {
    /// The microphone's level is `db` at `at`.
    pub fn hear(&mut self, db: Option<f32>, at: Instant) {
        self.since.get_or_insert(at);
        let past = self.asked.replace(at).map_or(0., |a| at.saturating_duration_since(a).as_secs_f32());
        let level = db.map(loudness);
        self.now = level.map(|l| l.max(self.now.unwrap_or(0.) * SINKS.0.powf(past / SINKS.1)));
        let Some(l) = level else { return };
        if self.next.is_none_or(|n| at >= n) {
            if self.bars.len() == BARS {
                self.bars.remove(0);
            }
            self.bars.push(l);
            self.next = Some(at + PER_BAR);
        } else if let Some(b) = self.bars.last_mut() {
            *b = b.max(l);
        }
    }

    pub fn live(&self, time: f32, at: Instant) -> Live {
        Live { time, since: self.since.map_or(Duration::ZERO, |s| at.saturating_duration_since(s)), bars: self.bars.clone(), now: self.now }
    }
}

/// A try's number in its box, filled for the chosen one.
pub(crate) fn number(id: BlockId, n: u32, chosen: bool) -> Stateful<Div> {
    use crate::design::Pointer as _;
    video_look::numeral(n, chosen.then(|| (color::primary(), color::primary_foreground())))
        .id(("try", id.0 as usize))
        .debug_selector(move || format!("try-{}", id.0))
        .aria_label(format!("Try {n}"))
        .cursor_control()
        .when(!chosen, |d| d.hover(|s| s.bg(video_look::wash()).text_color(color::foreground())))
}

/// "…": the numbers left out; a click shows them all.
pub(crate) fn dots(id: BlockId) -> Stateful<Div> {
    use crate::design::Pointer as _;
    div()
        .id(("tries-all", id.0 as usize))
        .debug_selector(move || format!("tries-all-{}", id.0))
        .flex_none()
        .px(px(4.))
        .text_color(color::muted_foreground())
        .cursor_control()
        .hover(|d| d.text_color(color::foreground()))
        .aria_label("Show all tries")
        .child("\u{2026}")
}

/// The number of the try that's being recorded.
pub(crate) fn coming(n: u32, live: &Live) -> Div {
    // It breathes only where the level is drawn as it goes.
    let solid = if live.now.is_some() { video_look::pulse(live.since) } else { 1. };
    video_look::numeral(n, Some((color::delete_fill(), color::delete_fill_foreground()))).opacity(solid)
}

pub(crate) fn muted(s: impl Into<SharedString>) -> Div {
    div().flex_none().text_color(color::muted_foreground()).child(s.into())
}

/// The waveform's box; the caller puts it in.
pub(crate) fn wave_box(id: impl Into<ElementId>, least: f32) -> Stateful<Div> {
    div().id(id).relative().flex_1().min_w(px(least)).h(px(WAVE_H))
}

/// The strip's parts, in their order.
pub(crate) struct Strip {
    /// What its numbers are found by.
    pub name: SharedString,
    pub numbers: Vec<AnyElement>,
    /// Past this height they scroll.
    pub most: Option<f32>,
    /// Said where there's no number; without it, there are no tries.
    pub none: Option<&'static str>,
    /// Before the waveform, the waveform, and after it.
    pub sound: Vec<AnyElement>,
    /// With less room than this beside the numbers, those go below them.
    pub least: f32,
}

pub(crate) fn strip(s: Strip) -> Div {
    let name = s.name.clone();
    let tries = (!s.numbers.is_empty() || s.none.is_some()).then(|| {
        let numbers = div()
            .id(s.name)
            .debug_selector(move || name.to_string())
            .flex()
            .flex_wrap()
            .min_w_0()
            // Cut off only where there may be more than fit: a number that
            // lands comes from below.
            .when_some(s.most, |d, most| d.max_h(px(most)).when(s.numbers.len() > 9, |d| d.overflow_y_scroll()))
            .gap(px(4.))
            .children(s.none.filter(|_| s.numbers.is_empty()).map(muted))
            .children(s.numbers);
        div().flex().items_center().gap(px(8.)).min_w_0().child(muted("Tries")).child(numbers)
    });
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(14.))
        .gap_y(px(6.))
        .children(tries)
        // Its basis, not its least width: alone in its row it's as narrow
        // as that is.
        .child(div().flex().flex_grow_1().flex_shrink_1().flex_basis(px(s.least)).min_w_0().items_center().gap(px(10.)).children(s.sound))
}

/// "Recording try 2, 0:04".
pub(crate) fn recording_words(n: Option<u32>, time: f32) -> String {
    let time = crate::clip::clock(time);
    n.map_or_else(|| format!("Recording {time}"), |n| format!("Recording try {n}, {time}"))
}

/// The line under the strip: a red dot while it records, and `words`. The
/// caller may add to it.
pub(crate) fn said(records: bool, words: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(shape::ui_small()))
        .text_color(color::muted_foreground())
        .when(records, |d| d.child(div().flex_none().size(px(8.)).rounded_full().bg(color::destructive())))
        .child(words)
}

#[cfg(test)]
#[path = "tries_strip_tests.rs"]
mod tests;
