//! After Publish…, when a person looks at the pack before others can see
//! it (docs/design/deploy.md, "When a pack waits for a check"): a card that says so, in place of
//! the "Published" line. My Packs shows it too, with Take Back….

use crate::app::Workspace;
use crate::design::button::{Kind, button};
use crate::design::{color, dialog, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;

actions!(packs_held, [CloseHeld]);

const CONTEXT: &str = "PackHeld";

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseHeld, Some(CONTEXT))]);
}

pub struct HeldCard {
    title: String,
    /// "6 notes · 4 pictures"
    counts: String,
    /// A new version of a pack that's up.
    update: bool,
    /// The author hears by email.
    mailed: bool,
    pub(crate) focus: FocusHandle,
}

/// What the card says under its title. `update`: a version before it is up.
fn words(update: bool, mailed: bool) -> [String; 2] {
    let what = if update { "A person looks at this version before others can see it. The version before it stays up until then." } else { "A person looks at your pack before others can see it." };
    let hear = if mailed { "We\u{2019}ll email you when that\u{2019}s done." } else { "It will show in My Packs when that\u{2019}s done." };
    let back = if update { "You can keep working on your notes." } else { "You can keep working on your notes. To take the pack back, open My Packs." };
    [format!("{what} {hear}"), back.into()]
}

impl Workspace {
    pub(crate) fn open_held(&mut self, title: String, counts: String, update: bool, mailed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.packs.held = Some(HeldCard { title, counts, update, mailed, focus });
        cx.notify();
    }

    fn close_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.packs.held.take().is_some() {
            self.refocus_editor(window, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
impl crate::packs_ui::PacksState {
    /// Everything the card says.
    pub fn held_words(&self) -> Option<Vec<String>> {
        let h = self.held.as_ref()?;
        let [a, b] = words(h.update, h.mailed);
        Some(vec![heading(&h.title), h.counts.clone(), a, b])
    }
}

fn heading(title: &str) -> String {
    format!("\u{201C}{title}\u{201D} is waiting for a check")
}

pub fn render(ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let h = ws.packs.held.as_ref()?;
    let [first, second] = words(h.update, h.mailed);
    let view = window.viewport_size();
    Some(
        dialog::backdrop()
            .on_mouse_down(MouseButton::Left, cx.listener(|ws, _, window, cx| ws.close_held(window, cx)))
            .child(
                dialog::card("pack-held", view)
                    .w(px(600f32.min(f32::from(view.width) - 48.).max(0.)))
                    .key_context(CONTEXT)
                    .track_focus(&h.focus)
                    .on_action(cx.listener(|ws, _: &CloseHeld, window, cx| ws.close_held(window, cx)))
                    .child(
                        div()
                            .px(px(24.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .border_b_1()
                            .border_color(color::border())
                            .child(div().text_size(px(shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child(heading(&h.title)))
                            .when(!h.counts.is_empty(), |d| d.child(div().text_size(px(shape::ui_text())).text_color(color::muted_foreground()).child(h.counts.clone()))),
                    )
                    .child(
                        div()
                            .px(px(24.))
                            .py(px(18.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .text_size(px(shape::ui_text()))
                            .child(div().child(first))
                            .child(div().text_color(color::muted_foreground()).child(second)),
                    )
                    .child(
                        div()
                            .px(px(24.))
                            .py(px(14.))
                            .border_t_1()
                            .border_color(color::border())
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(button("pack-held-mine", "Open My Packs", Kind::Secondary, true).on_click(cx.listener(|ws, _, window, cx| {
                                ws.close_held(window, cx);
                                ws.open_my_packs(window, cx);
                            })))
                            .child(button("pack-held-done", "Done", Kind::Primary, true).on_click(cx.listener(|ws, _, window, cx| ws.close_held(window, cx)))),
                    ),
            )
            .into_any_element(),
    )
}
