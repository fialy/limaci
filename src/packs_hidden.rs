//! Hide this Author, from a pack's page: the question, Undo, and the list
//! as the windows see it. The list itself, and bringing it together with
//! the account's, is the engine's (`pack_hidden`), as on the phone.

use crate::app::Workspace;
use crate::design::button::{Kind, button};
use crate::design::{color, dialog, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_engine::pack_hidden;
use learning_skills_net::packs::{Hidden, PackError};

actions!(packs_hidden, [CancelHide]);

const CONTEXT: &str = "PacksHide";

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CancelHide, Some(CONTEXT))]);
}

/// Whom this library hides, for every window.
#[derive(Clone, Default)]
struct HiddenAuthors(Vec<Hidden>);

impl Global for HiddenAuthors {}

fn read() -> Vec<Hidden> {
    let mut all = Vec::new();
    crate::persistence::with_conn(|c| all = pack_hidden::hidden(c));
    all
}

/// Read the list again, and draw what shows it.
pub fn reload(cx: &mut App) {
    cx.set_global(HiddenAuthors(read()));
}

/// Whom this library hides, the newest first.
pub fn list(cx: &App) -> Vec<Hidden> {
    cx.try_global::<HiddenAuthors>().map(|h| h.0.clone()).unwrap_or_else(read)
}

/// Call `f` whenever the list changes, while the subscription is held.
pub fn observe<T: 'static>(cx: &mut Context<T>, f: impl Fn(&mut T, &mut Context<T>) + 'static) -> Subscription {
    cx.observe_global::<HiddenAuthors>(f)
}

fn change(f: impl FnOnce(&rusqlite::Connection) -> Result<(), String>, cx: &mut App) -> Result<(), String> {
    let mut done = Err("That couldn't be saved. Try again.".to_string());
    crate::persistence::with_conn(|c| done = f(c));
    reload(cx);
    sync(cx);
    done
}

pub fn hide(author_id: &str, name: &str, cx: &mut App) -> Result<(), String> {
    change(|c| pack_hidden::hide(c, author_id, name, crate::persistence::now()), cx)
}

pub fn unhide(author_id: &str, cx: &mut App) -> Result<(), String> {
    change(|c| pack_hidden::unhide(c, author_id, crate::persistence::now()), cx)
}

/// Bring the list and the account's together, in the background. Signed
/// out, or offline, nothing: it's the next time's.
pub fn sync(cx: &mut App) {
    let Some(b) = crate::packs_ui::backend(cx) else { return };
    let Some(server) = b.server.clone() else { return };
    cx.spawn(async move |cx| {
        let done = cx
            .background_executor()
            .spawn(async move {
                let Some((token, who)) = crate::account_client::signed_in(b.tokens.as_ref(), &server) else { return false };
                let account = pack_hidden::account_mark(&server, &who);
                let db = |e: rusqlite::Error| PackError::BadAnswer(e.to_string());
                pack_hidden::sync::<PackError>(
                    b.packs.as_ref(),
                    &token,
                    || pack_hidden::to_send(&crate::persistence::open().map_err(db)?, &account).map_err(db),
                    |round| pack_hidden::merge(&crate::persistence::open().map_err(db)?, &account, round).map_err(db),
                )
                .is_ok()
            })
            .await;
        if done {
            cx.update(reload);
        }
    })
    .detach();
}

/// The question, while it's asked.
pub(crate) struct HideAsk {
    author_id: String,
    name: String,
    error: Option<String>,
    pub(crate) focus: FocusHandle,
}

/// The author's name in a sentence.
pub(crate) fn named(name: &str) -> &str {
    if name.trim().is_empty() { "this author" } else { name }
}

impl Workspace {
    pub fn ask_hide_author(&mut self, author_id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.packs.hide = Some(HideAsk { author_id, name, error: None, focus });
        cx.notify();
    }

    /// As the report sheet's (`keep_report_keys`).
    pub(crate) fn keep_hide_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(a) = &self.packs.hide {
            window.focus(&a.focus, cx);
        }
    }

    fn cancel_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.packs.hide.take().is_some() {
            if let Some(v) = self.packs.find_view() {
                let f = v.read(cx).focus_handle(cx);
                window.focus(&f, cx);
            }
            cx.notify();
        }
    }

    fn hide_author(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.packs.hide.as_mut() else { return };
        let (id, name) = (ask.author_id.clone(), ask.name.clone());
        if let Err(e) = hide(&id, &name, cx) {
            ask.error = Some(e);
            cx.notify();
            return;
        }
        self.packs.hide = None;
        if let Some(v) = self.packs.find_view() {
            v.update(cx, |v, cx| v.back(window, cx));
        }
        crate::packs_download::show_toast(self, "Packs by ".into(), named(&name).into(), " are hidden.".into(), cx);
        crate::packs_download::offer_unhide(self, id);
    }
}

pub(crate) fn render(ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let a = ws.packs.hide.as_ref()?;
    Some(
        dialog::backdrop()
            // Find packs, under it, gets none of its clicks.
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|ws, _, window, cx| ws.cancel_hide(window, cx)))
            .child(
                dialog::alert_card("packs-hide", window.viewport_size())
                    .key_context(CONTEXT)
                    .track_focus(&a.focus)
                    .on_action(cx.listener(|ws, _: &CancelHide, window, cx| ws.cancel_hide(window, cx)))
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().text_size(px(shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child(format!("Hide packs by {}?", named(&a.name))))
                    .child(div().text_size(px(shape::ui_text())).child("You won\u{2019}t see their packs in Find packs. They aren\u{2019}t told. Copies you already downloaded stay."))
                    .when_some(a.error.clone(), |d, e| {
                        d.child(div().id("packs-hide-error").debug_selector(|| "packs-hide-error".into()).text_size(px(shape::ui_text())).text_color(color::destructive()).child(e))
                    })
                    .child(
                        div()
                            .pt(px(8.))
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(button("packs-hide-cancel", "Cancel", Kind::Secondary, true).on_click(cx.listener(|ws, _, window, cx| ws.cancel_hide(window, cx))))
                            .child(button("packs-hide-go", "Hide", Kind::Primary, true).on_click(cx.listener(|ws, _, window, cx| ws.hide_author(window, cx)))),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "packs_hidden_tests.rs"]
mod tests;
