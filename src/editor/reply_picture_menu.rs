//! A picture in an AI reply: a click on it, and its right-click menu: Open
//! Larger · Add to Note · — · Copy Image · Save As… · — · Show Source (a
//! drawing). A web picture has its address and no Add to Note, and before
//! it's loaded only the ways to load or open it. What they do is the
//! workspace's (`reply_picture_acts`): none of them gives the temporary
//! file's path.

use super::{Editor, EditorEvent, PictureAct, image};
use crate::design::menu::{EDGE, MenuItem, MenuSeparator, Popover};
use gpui::*;
use learning_skills_core::BlockId;

impl Editor {
    /// A click on the picture `src` in a reply. A drag is the selection's,
    /// and so is a click with a key held or a double one.
    pub(super) fn picture_clicked(&mut self, src: &str, ev: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.keys_before.take();
        if let ClickEvent::Mouse(m) = ev {
            let far = m.up.position - m.down.position;
            if !ev.standard_click() || ev.modifiers().modified() || ev.click_count() > 1 || f32::from(far.x).hypot(f32::from(far.y)) > crate::agent_click::SLOP {
                return;
            }
        }
        // Its own click: the panel's field doesn't take the keys, and the
        // press's own focus and caret are undone.
        crate::agent_click::link_opened();
        self.core.sel = None;
        if let Some(b) = &back {
            window.focus(b, cx);
        }
        cx.emit(EditorEvent::Picture(PictureAct::Larger { src: src.to_string(), back }));
        cx.notify();
    }

    pub(super) fn reply_picture_menu(&self, id: BlockId, at: Point<Pixels>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (src, _) = self.picture(id)?;
        let hash = crate::reply_pictures::drawn_hash(std::path::Path::new(&src));
        let web = image::is_remote(&src);
        let here = if web { image::reply_copy(&src).is_some() } else { hash.is_some() || image::file_of(&src).is_some() };
        let item = |key: &'static str, label: &'static str, act: PictureAct, cx: &mut Context<Self>| {
            MenuItem::new(key, label).on_click(cx.listener(move |ed, _, _, cx| {
                ed.close_context_menu(cx);
                cx.emit(EditorEvent::Picture(act.clone()));
            }))
        };
        let mut pop = Popover::new(("reply-picture-menu", self.spell.menus))
            .on_dismiss(cx.listener(|ed, _: &(), _, cx| ed.close_context_menu(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        if here {
            pop = pop.child(item("reply-pic-larger", "Open Larger", PictureAct::Larger { src: src.clone(), back: Some(self.focus.clone()) }, cx));
            if !web {
                let mut add = item("reply-pic-add", "Add to Note", PictureAct::Add(src.clone()), cx).disabled(!self.insert_note_open);
                if !self.insert_note_open {
                    add = add.hint(super::message_menu::INSERT_NEEDS_NOTE);
                }
                pop = pop.child(add);
            }
            pop = pop
                .child(MenuSeparator::new())
                .child(item("reply-pic-copy", "Copy Image", PictureAct::Copy(src.clone()), cx))
                .child(item("reply-pic-save", "Save As\u{2026}", PictureAct::SaveAs(src.clone()), cx));
        } else if web {
            let url = src.clone();
            pop = pop.child(MenuItem::new("reply-pic-load", "Load This Picture").on_click(cx.listener(move |ed, _, _, cx| {
                ed.close_context_menu(cx);
                image::load_in_reply(&url, cx);
            })));
        }
        if web {
            let (hit, address) = (super::render::LinkHit::Url(src.clone()), src.clone());
            pop = pop
                .child(MenuSeparator::new())
                .child(MenuItem::new("reply-pic-browser", "Open in the Browser").on_click(cx.listener(move |ed, _, _, cx| ed.open_link_from_menu(&hit, super::LinkOpen::Here, cx))))
                .child(MenuItem::new("reply-pic-address", "Copy Image Address").on_click(cx.listener(move |ed, _, _, cx| {
                    ed.close_context_menu(cx);
                    cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
                })));
        }
        if let Some(hash) = hash {
            let label = if crate::reply_pictures::source_shown(&hash) { "Hide Source" } else { "Show Source" };
            pop = pop.child(MenuSeparator::new()).child(MenuItem::new("reply-pic-source", label).on_click(cx.listener(move |ed, _, _, cx| {
                ed.close_context_menu(cx);
                cx.emit(EditorEvent::SvgSource(hash.clone()));
            })));
        }
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(EDGE)).child(pop)).with_priority(1).into_any_element())
    }
}
