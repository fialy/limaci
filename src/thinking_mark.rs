//! The thinking mark: five see-through circles, each growing and shrinking
//! in its own place, one after the other (the owner's pick of 2026-12-30, back
//! on 2026-12-31 after a snail and a spiral). For
//! "Thinking" and every state with no step of its own; a step has its
//! picture (`line_mark`).
//!
//! **It moves in the scene**, as the lines do: each circle is one
//! `TimedTransformation`, so the window isn't rendered for it. GPUI counts
//! every period from the app's start and has no phase, so a circle that's
//! ahead gets a period a hair longer or shorter, that is just that far into
//! its round now (`period`). They drift apart very slowly; before it can
//! be seen the window is drawn once more, which sets them right (`again`):
//! each minute or so, and more often in the app's first minutes.

use crate::design::{color, motion};
use crate::line_mark::SIDE;
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::time::{Duration, Instant};

/// Points square. It stands on the middle of a line's place (`SIDE`).
pub(crate) const WIDE: f32 = 20.;
/// The drawing's own units.
const BOX: f32 = 24.;
/// Round the box, in those: a circle goes a little over its left edge, and
/// isn't cut off there.
const OVER: f32 = 2.;
/// Of the one colour, for each circle.
const SEEN: f32 = 0.34;
/// Out and back, in seconds.
const ROUND: f32 = 2.8;
const SMALLEST: f32 = 0.5;
/// It's slow: 30 a second is a tenth of a point each.
const FPS: f32 = 30.;
/// How far a circle may be from its moment, in seconds.
const DRIFT: f32 = 0.05;

struct Circle {
    at: (f32, f32),
    r: f32,
    /// How far it already is in its round, in seconds.
    ahead: f32,
}

const fn circle(x: f32, y: f32, r: f32, ahead: f32) -> Circle {
    Circle { at: (x, y), r, ahead }
}

/// Back to front.
const CIRCLES: [Circle; 5] = [
    circle(11.53, 10.81, 10.70, 0.),
    circle(14.02, 14.80, 9.62, 0.56),
    circle(6.97, 11.95, 8.01, 1.12),
    circle(10.99, 18.40, 5.36, 1.68),
    circle(6.64, 16.64, 3.34, 2.24),
];
/// The one whose round is the mark's own; the others are at most two
/// fifths of a round from it.
const MIDDLE: usize = 2;

/// The SVG called `path`, if it's one of the circles.
pub(crate) fn svg_of(path: &str) -> Option<String> {
    let i: usize = path.strip_prefix("thinking/")?.strip_suffix(".svg")?.parse().ok()?;
    let Circle { at: (x, y), r, .. } = CIRCLES.get(i)?;
    Some(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-{OVER} -{OVER} {0} {0}"><circle cx="{x}" cy="{y}" r="{r}" fill="#000"/></svg>"##, BOX + 2. * OVER))
}

/// Circle `i`'s period, when the scene's clock has run for `ran` and the
/// mark, begun when it had run for `began`, is drawn.
fn period(i: usize, began: Duration, ran: Duration) -> Duration {
    let (began, ran) = (began.as_secs_f64(), ran.as_secs_f64());
    let part = |i: usize| f64::from(CIRCLES[i].ahead / ROUND);
    // The mark's own round: near `ROUND`, and the middle circle is where it
    // should be without a change.
    let rounds = (began / f64::from(ROUND) - part(MIDDLE)).round();
    let round = if rounds < 1. { f64::from(ROUND) } else { began / (rounds + part(MIDDLE)) };
    // How far circle `i` is in its round now, 0 to 1.
    let into = ((ran - began) / round + part(i)).rem_euclid(1.);
    let rounds = (ran / round - into).round();
    // (In the app's first seconds there's no such period.)
    Duration::from_secs_f64(if rounds < 1. { round } else { ran / (rounds + into) })
}

/// `scale` of circle `i` from its own middle: a layer is scaled from the
/// box's, so it's moved back by as much.
fn scaled(i: usize, scale: f32) -> Transformation {
    let back = |v: f32| px((1. - scale) * (v - BOX / 2.) * WIDE / BOX);
    let (x, y) = CIRCLES[i].at;
    Transformation::scale(size(scale, scale)).with_translation(point(back(x), back(y)))
}

/// Out and back; `EaseInOut` is cubic-bezier(.45, 0, .55, 1).
fn moves(i: usize, period: Duration) -> TimedTransformation {
    TimedTransformation::new(period).from(scaled(i, 1.)).to(scaled(i, SMALLEST)).with_easing(Easing::EaseInOut).alternate().with_max_fps(FPS)
}

/// The mark, begun at `since`; none, or under Reduce Motion: standing still,
/// every circle whole.
pub(crate) fn view(since: Option<Instant>, cx: &App) -> AnyElement {
    let now = cx.background_executor().now();
    let clock = since.filter(|_| !motion::ai_panel_still(cx)).zip(crate::ai_mark::elapsed(cx)).map(|(s, ran)| (ran.saturating_sub(now.saturating_duration_since(s)), ran));
    let ink = color::plum().opacity(SEEN);
    let wide = WIDE * (BOX + 2. * OVER) / BOX;
    let layer = |i: usize| {
        let s = svg().path(format!("thinking/{i}.svg")).absolute().top_0().left_0().size(px(wide)).text_color(ink);
        let Some((began, ran)) = clock else { return s };
        let t = moves(i, period(i, began, ran));
        // A picture made without a screen has no frames: the moment, by hand.
        #[cfg(test)]
        if crate::line_mark::tests::FROZEN.get() {
            return s.with_transformation(scaled(i, tests::scale_at(period(i, began, ran), ran)));
        }
        s.with_timed_transformation(t)
    };
    let over = (wide - SIDE) / 2.;
    div()
        .debug_selector(|| "thinking-circles".into())
        .relative()
        .flex_none()
        .size(px(SIDE))
        .child(div().absolute().top(px(-over)).left(px(-over)).size(px(wide)).children((0..CIRCLES.len()).map(layer)))
        // For the tests: whether it moves.
        .when(clock.is_some(), |d| d.child(div().absolute().size_full().debug_selector(|| "mark-moving".into())))
        .into_any_element()
}

/// How long the circles stay together (`DRIFT`) as they're drawn now; in
/// the app's first minute they may be a little further apart.
pub(crate) fn again(cx: &App) -> Option<Duration> {
    // A circle two fifths of a round off drifts by that much in as long as
    // the clock has run.
    let ran = crate::ai_mark::elapsed(cx).filter(|_| !motion::ai_panel_still(cx))?;
    Some(ran.mul_f32(DRIFT / (0.4 * ROUND)).max(Duration::from_secs(2)))
}

#[cfg(test)]
#[path = "thinking_mark_tests.rs"]
mod tests;
