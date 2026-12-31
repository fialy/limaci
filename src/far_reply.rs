//! A finished answer far out of view isn't laid out or painted: its room
//! is kept, as tall as it last was, so a long chat costs no more to draw
//! than a short one (each move of Live's bars draws the whole window).
//! Not one with a picture, selected text, an open menu or the keys in it.

use crate::app::ReplyView;
use crate::editor::text::Look;
use gpui::*;
use learning_skills_core::{Block, BlockKind};
use std::cell::Cell;
use std::rc::Rc;

/// How tall an answer last was, in a panel this wide with this look.
pub(crate) type Tall = Rc<Cell<Option<(f32, Look, Pixels)>>>;

pub(crate) struct FarReply {
    reply: AnyElement,
    tall: Tall,
    wide: f32,
    /// Always laid out (`stays`).
    whole: bool,
    keys: FocusHandle,
}

/// Answer `v`, in a panel `wide`. `whole`: laid out wherever it is.
pub(crate) fn far_reply(v: &ReplyView, wide: f32, whole: bool, cx: &App) -> FarReply {
    let ed = v.editor.read(cx);
    let whole = whole || !v.settled() || ed.in_use() || ed.core.doc.blocks.iter().any(grows);
    FarReply { reply: v.editor.clone().into_any_element(), tall: v.tall.clone(), wide, whole, keys: ed.focus.clone() }
}

/// More than a view away from what's in view.
pub(crate) fn far(bounds: Bounds<Pixels>, window: &Window) -> bool {
    let view = window.content_mask().bounds;
    bounds.bottom() < view.top() - view.size.height || bounds.top() > view.bottom() + view.size.height
}

/// A picture is as tall as it turns out to be once it's there.
fn grows(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Image { .. } | BlockKind::File { .. } | BlockKind::Audio { .. }) || b.children.iter().any(grows)
}

impl Element for FarReply {
    /// Its room, by the height it had.
    type RequestLayoutState = Option<Pixels>;
    /// Drawn.
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Option<Pixels>) {
        // (VoiceOver reads all of the chat, and the keys work in what's
        // drawn: ⌘C with text selected in it.)
        let whole = self.whole || self.keys.is_focused(window) || window.is_a11y_active();
        let known = self.tall.get().filter(|(w, look, _)| !whole && *w == self.wide && *look == crate::editor::text::look());
        let Some((_, _, h)) = known else { return (self.reply.request_layout(window, cx), None) };
        let style = Style { size: size(relative(1.).into(), h.into()), flex_shrink: 0., ..Default::default() };
        (window.request_layout(style, None, cx), Some(h))
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, room: &mut Option<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        let Some(h) = *room else {
            self.reply.prepaint(window, cx);
            self.tall.set(Some((self.wide, crate::editor::text::look(), bounds.size.height)));
            return true;
        };
        if far(bounds, window) {
            return false;
        }
        let is = self.reply.layout_as_root(size(bounds.size.width.into(), AvailableSpace::MinContent), window, cx);
        self.reply.prepaint_at(bounds.origin, window, cx);
        // It grew or shrank since (a picture came, a table was opened).
        if (is.height - h).abs() > px(0.5) {
            self.tall.set(None);
            window.request_animation_frame();
        }
        true
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Option<Pixels>, drawn: &mut bool, window: &mut Window, cx: &mut App) {
        if *drawn {
            self.reply.paint(window, cx);
        }
    }
}

#[cfg(test)]
#[path = "far_reply_tests.rs"]
mod tests;
