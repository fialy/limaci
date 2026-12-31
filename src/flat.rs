//! The flat layout (Settings, Look, Layout; the owner, 2026-12-30): the same
//! colours as Floating page without its gaps. The note and the AI panel
//! have no gap, corners or shadow; one thin line stands between them, the
//! sidebar and the right list, and one runs under the title row, where the
//! open tab joins the note.
//!
//! Floating is what's saved nowhere: a library without the setting, or with
//! one this app doesn't know, is Floating.

use crate::app::{HEADER_H, Workspace};
use crate::design::color;
use gpui::prelude::FluentBuilder;
use gpui::*;

pub use crate::theme::flat as on;

/// The open tab curves out this far to each side, into the line under it.
pub const CURVE: f32 = 10.;
/// Its bottom, from its top.
const FOOT: f32 = HEADER_H - 9.;

/// Room in the tab row before the first tab, for the open one's curve.
pub fn lead() -> f32 {
    if on() { CURVE } else { 0. }
}

fn upright(id: &'static str, at: crate::divider::At, top: f32) -> AnyElement {
    div()
        .debug_selector(move || id.into())
        .absolute()
        .top(px(top))
        .bottom_0()
        .map(|d| match at {
            crate::divider::At::Left(x) => d.left(px(x)),
            crate::divider::At::Right(x) => d.right(px(x)),
        })
        .w(px(1.))
        .bg(color::flat_line())
        .into_any_element()
}

/// The lines between the panels, for the row of panels (under the title
/// row): beside the sidebar and the right list from the window's top, beside
/// the AI panel from under the title row. Each is the last point of the
/// panel it belongs to, on the side of the note.
pub fn lines(ws: &Workspace, sidebar: Option<f32>, ai: Option<f32>, list: Option<f32>) -> Vec<AnyElement> {
    use crate::divider::At;
    if !on() || ws.fit().alone.is_some() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend(sidebar.map(|w| upright("flat-sidebar", At::Left(w - 1.), -HEADER_H)));
    out.extend(ai.map(|w| upright("flat-ai", At::Right(list.unwrap_or(0.) + w - 1.), 0.)));
    out.extend(list.map(|w| upright("flat-list", At::Right(w - 1.), -HEADER_H)));
    out
}

/// The line under the title row, from the sidebar to the right list. The
/// row is drawn over it, and with it the open tab.
pub fn title_line(left: f32, right: f32) -> Option<AnyElement> {
    on().then(|| div().debug_selector(|| "flat-title".into()).absolute().bottom_0().left(px(left)).right(px(right)).h(px(1.)).bg(color::flat_line()).into_any_element())
}

/// The open tab's outline, for a tab at `b`: from the line on its left,
/// round it, to the line on its right.
fn outline(p: &mut PathBuilder, b: Bounds<Pixels>) {
    let w = f32::from(b.size.width);
    let at = |x: f32, y: f32| point(b.left() + px(x - CURVE), b.top() + px(y - 1.));
    let r = px(8.);
    p.move_to(at(0., 39.5));
    p.cubic_bezier_to(at(10., 31.), at(6., 39.5), at(10., 37.));
    p.line_to(at(10., 8.5));
    p.arc_to(point(r, r), px(0.), false, true, at(18., 0.5));
    p.line_to(at(w + 2., 0.5));
    p.arc_to(point(r, r), px(0.), false, true, at(w + 10., 8.5));
    p.line_to(at(w + 10., 31.));
    p.cubic_bezier_to(at(w + 20., 39.5), at(w + 10., 37.), at(w + 14., 39.5));
}

/// The open tab's ground, drawn behind it: the note's colour down to the
/// note, and the line round it.
pub fn open_tab() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |b, _, window, _| {
            let mut fill = PathBuilder::fill();
            outline(&mut fill, b);
            fill.line_to(point(b.right() + px(CURVE), b.top() + px(FOOT)));
            fill.line_to(point(b.left() - px(CURVE), b.top() + px(FOOT)));
            fill.close();
            if let Ok(p) = fill.build() {
                window.paint_path(p, color::background());
            }
            let mut line = PathBuilder::stroke(px(1.));
            outline(&mut line, b);
            if let Ok(p) = line.build() {
                window.paint_path(p, color::flat_line());
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
#[path = "flat_tests.rs"]
mod tests;
