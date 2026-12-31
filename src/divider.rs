//! The side panels' dividers, the same on both sides: an `HIT_W` strip at
//! the panel's inner edge (a thin grey line while it's pointed at, darker
//! while dragged, as every divider shows it: `strip`), a drag that follows the
//! pointer anywhere in the window and is saved on release wherever that
//! is, widths kept within `SIDEBAR_MIN_W`..`SIDEBAR_MAX_W` and remembered,
//! and a double-click back to `SIDEBAR_W`.

use crate::app::{SIDEBAR_MAX_W, SIDEBAR_MIN_W, SIDEBAR_W, Workspace};
use crate::design::color;
use gpui::prelude::FluentBuilder;
use gpui::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// The sidebar: its right edge; dragging right widens it.
    Left,
    /// The right panel: its left edge; dragging left widens it.
    Right,
}

impl Side {
    fn key(self) -> &'static str {
        match self {
            Side::Left => "sidebar.width",
            Side::Right => "right.width",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Side::Left => "sidebar-resize",
            Side::Right => "right-resize",
        }
    }

    fn width(self, ws: &mut Workspace) -> &mut f32 {
        match self {
            Side::Left => &mut ws.sidebar_width,
            Side::Right => &mut ws.right_width,
        }
    }

    fn drag(self, ws: &mut Workspace) -> &mut Option<(f32, f32)> {
        match self {
            Side::Left => &mut ws.sidebar_drag,
            Side::Right => &mut ws.right_drag,
        }
    }

    /// The width for a drag from `x0` (width `w0` then) to `x`.
    fn dragged(self, w0: f32, x0: f32, x: f32) -> f32 {
        let dx = x - x0;
        let w = match self {
            Side::Left => w0 + dx,
            Side::Right => w0 - dx,
        };
        w.clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
    }
}

/// The pointer came onto (`true`) or left divider `id`.
pub fn hover(ws: &mut Workspace, id: &'static str, on: bool, cx: &mut Context<Workspace>) {
    if on {
        ws.divider_hover = Some(id);
    } else if ws.divider_hover == Some(id) {
        ws.divider_hover = None;
    }
    cx.notify();
}

fn save(side: Side, ws: &mut Workspace) {
    let w = *side.width(ws);
    crate::persistence::write_meta(side.key(), &format!("{w}"));
}

/// Every divider's grab area: the sidebar's, the right panel's and the AI
/// panel's (the owner, on 1029: one look and feel for all three).
pub const HIT_W: f32 = 12.;
/// The line it shows, pointed at or dragged.
pub const LINE_W: f32 = 1.;
/// Beside the note's sheet, the line stands this far off the sheet's edge:
/// the middle of the gap on its right, as far in from it on its left.
pub const OFF_SHEET: f32 = crate::design::shape::SHEET_GAP / 2.;

/// Where the middle of a divider is, from its parent's left or right edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    Left(f32),
    Right(f32),
}

/// What a divider shows: nothing at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    No,
    Pointed,
    Dragged,
}

impl Lit {
    pub fn color(self) -> Option<Hsla> {
        match self {
            Lit::No => None,
            Lit::Pointed => Some(color::divider_pointed()),
            Lit::Dragged => Some(color::divider_dragged()),
        }
    }
}

/// How divider `id` shows now.
pub fn lit(ws: &Workspace, id: &'static str, dragging: bool) -> Lit {
    match (dragging, ws.divider_hover == Some(id)) {
        (true, _) => Lit::Dragged,
        (false, true) => Lit::Pointed,
        _ => Lit::No,
    }
}

/// Divider `id`: its grab strip, and the thin grey line down its middle
/// while it's pointed at or dragged (the owner's pick, 2026-12-30), at once.
/// Its parent is the row of panels, under the title row, and it's drawn
/// after them all: over the sheet and its shadow.
pub fn strip(id: &'static str, at: At, lit: Lit, cx: &mut Context<Workspace>) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .absolute()
        .top_0()
        .bottom_0()
        .map(|d| match at {
            At::Left(x) => d.left(px(x - HIT_W / 2.)),
            At::Right(x) => d.right(px(x - HIT_W / 2.)),
        })
        .w(px(HIT_W))
        .cursor(CursorStyle::ResizeLeftRight)
        .on_hover(cx.listener(move |ws, on: &bool, _, cx| hover(ws, id, *on, cx)))
        // Up through the title row to the window's top edge, only drawn:
        // the row's buttons and its drag are as ever.
        .children(lit.color().map(|c| {
            div()
                .absolute()
                // (The flat AI panel's ends under the title row.)
                .top(px(if crate::flat::on() && id == "agent-resize" { 0. } else { -crate::app::HEADER_H }))
                .bottom_0()
                .left(px((HIT_W - LINE_W) / 2.))
                .w(px(LINE_W))
                .bg(c)
                .debug_selector(move || format!("{id}-lit"))
        }))
}

/// The divider of `side`'s panel.
pub fn handle(side: Side, at: At, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let dragging = match side {
        Side::Left => ws.sidebar_drag.is_some(),
        Side::Right => ws.right_drag.is_some(),
    };
    strip(side.id(), at, lit(ws, side.id(), dragging), cx)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |ws, ev: &MouseDownEvent, _, cx| {
                // A list's scroll thumb under the strip has the press.
                if crate::design::scroll::thumb_pressed(ev) {
                    return;
                }
                cx.stop_propagation();
                if ev.click_count >= 2 {
                    *side.drag(ws) = None;
                    *side.width(ws) = SIDEBAR_W;
                    save(side, ws);
                } else {
                    let w = *side.width(ws);
                    *side.drag(ws) = Some((f32::from(ev.position.x), w));
                }
                cx.notify();
            }),
        )
        .when(dragging, |d| d.child(drag_listeners(side, cx)))
        .into_any_element()
}

/// The dividers of the row of panels, drawn over it. `sidebar`, `ai` and
/// `list`: how wide each one shown is. `sheet_before_list`: a sheet, the
/// note's or the AI's, is right before the list.
pub fn all(ws: &Workspace, sidebar: Option<f32>, ai: Option<f32>, list: Option<f32>, sheet_before_list: bool, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    // (One panel has the window: nothing to drag.)
    if ws.fit().alone.is_some() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let right = list.unwrap_or(0.);
    if crate::flat::on() {
        // On the lines that are always there (`flat::lines`).
        out.extend(sidebar.map(|w| handle(Side::Left, At::Left(w - LINE_W / 2.), ws, cx)));
        out.extend(ai.map(|w| crate::agent_panel::resize_handle(At::Right(right + w - LINE_W / 2.), ws, cx)));
        out.extend(list.map(|w| handle(Side::Right, At::Right(w - LINE_W / 2.), ws, cx)));
        return out;
    }
    out.extend(sidebar.map(|w| handle(Side::Left, At::Left(w - OFF_SHEET), ws, cx)));
    out.extend(ai.map(|w| crate::agent_panel::resize_handle(At::Right(right + crate::design::shape::SHEET_GAP + w + OFF_SHEET), ws, cx)));
    out.extend(list.map(|w| handle(Side::Right, At::Right(w + if sheet_before_list { OFF_SHEET } else { 0. }), ws, cx)));
    out
}

/// While dragged: the pointer anywhere in the window, and its release.
fn drag_listeners(side: Side, cx: &mut Context<Workspace>) -> AnyElement {
    let ws = cx.entity();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let e = ws.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                e.update(cx, |ws, cx| {
                    let Some((x0, w0)) = *side.drag(ws) else { return };
                    if ev.pressed_button != Some(MouseButton::Left) {
                        // Let go where no up came (outside the window).
                        *side.drag(ws) = None;
                        save(side, ws);
                    } else {
                        *side.width(ws) = side.dragged(w0, x0, f32::from(ev.position.x)).min(ws.side_room(side));
                    }
                    cx.notify();
                });
            });
            let e = ws.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    e.update(cx, |ws, cx| {
                        if side.drag(ws).take().is_some() {
                            save(side, ws);
                        }
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}
