//! Report this Pack, from a pack's page: the website's form as a sheet
//! over Find packs. It needs no account. What's typed stays if it can't be
//! sent, goes when the sheet closes, and is written down nowhere.

use crate::app::Workspace;
use crate::design::button::{Kind, button};
use crate::design::text_field::{TextField, TextFieldEvent, has_keys};
use crate::design::{Pointer, color, dialog, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_engine::pack_server::{MAX_REPORT_TEXT, check_report, pack_report_reasons};
use learning_skills_net::packs::PackError;

actions!(packs_report, [CloseReport]);

const CONTEXT: &str = "PacksReport";
const CANT_REACH: &str = "Can't reach the server. What you typed stays here; try again when you're online.";
const WIDTH: f32 = 560.;
/// The card's head and foot; the form between them scrolls in the rest.
const HEAD_AND_FOOT: f32 = 150.;

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseReport, Some(CONTEXT))]);
}

pub(crate) struct ReportSheet {
    id: String,
    /// "“Waves” by Ana."
    pack: String,
    /// One of `pack_report_reasons`; nothing is chosen at first.
    reason: Option<String>,
    text: Entity<TextField>,
    email: Entity<TextField>,
    sending: bool,
    sent: bool,
    pub(crate) error: Option<String>,
    pub(crate) focus: FocusHandle,
    _events: [Subscription; 2],
}

impl ReportSheet {
    #[cfg(test)]
    pub fn sent(&self) -> bool {
        self.sent
    }

    #[cfg(test)]
    pub fn fields(&self) -> (Entity<TextField>, Entity<TextField>) {
        (self.text.clone(), self.email.clone())
    }

    /// Something typed that closing would lose.
    fn holds_words(&self, cx: &App) -> bool {
        !self.sent && (!self.text.read(cx).text().trim().is_empty() || !self.email.read(cx).text().trim().is_empty())
    }

    fn ready(&self, cx: &App) -> bool {
        !self.sending && self.reason.is_some() && !self.email.read(cx).text().trim().is_empty()
    }
}

impl Workspace {
    pub fn open_report(&mut self, id: String, title: &str, author: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.new(|cx| TextField::new(cx).multi_line(4).edit_menu());
        let email = cx.new(|cx| TextField::new(cx).placeholder("name@example.org").edit_menu());
        let watch = |f: &Entity<TextField>, sends: bool, cx: &mut Context<Self>| {
            cx.subscribe_in(f, window, move |ws, _, ev: &TextFieldEvent, window, cx| match ev {
                TextFieldEvent::Cancel => ws.close_report(window, cx),
                TextFieldEvent::Submit { .. } if sends => ws.send_report(window, cx),
                TextFieldEvent::Submit { .. } => {}
                TextFieldEvent::Changed => {
                    if let Some(s) = ws.packs.report.as_mut() {
                        s.error = None;
                    }
                    cx.notify();
                }
            })
        };
        let _events = [watch(&text, false, cx), watch(&email, true, cx)];
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let pack = if author.trim().is_empty() { format!("\u{201C}{title}\u{201D}.") } else { format!("\u{201C}{title}\u{201D} by {author}.") };
        self.packs.report = Some(ReportSheet { id, pack, reason: None, text, email, sending: false, sent: false, error: None, focus, _events });
        cx.notify();
    }

    /// Close the sheet; the pack's page stays.
    pub fn close_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.packs.report.take().is_some() {
            if let Some(v) = self.packs.find_view() {
                let f = v.read(cx).focus_handle(cx);
                window.focus(&f, cx);
            }
            cx.notify();
        }
    }

    fn choose_report_reason(&mut self, reason: String, cx: &mut Context<Self>) {
        if let Some(s) = self.packs.report.as_mut().filter(|s| !s.sending) {
            s.reason = Some(reason);
            s.error = None;
        }
        cx.notify();
    }

    /// The keys stay with the sheet when something under it is opened (a
    /// pack's link, Find Packs from the menu).
    pub(crate) fn keep_report_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.packs.report.as_ref() {
            window.focus(&s.focus, cx);
        }
        self.keep_hide_keys(window, cx);
    }

    fn send_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = crate::packs_ui::backend(cx).filter(|b| b.server.is_some()) else { return };
        let Some(s) = self.packs.report.as_mut() else { return };
        if !s.ready(cx) || s.sent {
            return;
        }
        let Some(reason) = s.reason.clone() else { return };
        let checked = check_report(&reason, s.email.read(cx).text(), s.text.read(cx).text());
        let (email, text) = match checked {
            Ok(r) => r,
            Err(e) => {
                s.error = Some(e);
                cx.notify();
                return;
            }
        };
        s.sending = true;
        s.error = None;
        // An answer for a sheet closed meanwhile, or opened again since,
        // is nobody's.
        let (id, sheet) = (s.id.clone(), s.email.entity_id());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = cx.background_executor().spawn(async move { b.packs.report(&id, &reason, &email, &text) }).await;
            let _ = this.update_in(cx, |ws, window, cx| {
                let Some(s) = ws.packs.report.as_mut().filter(|s| s.email.entity_id() == sheet) else { return };
                s.sending = false;
                match r {
                    Ok(()) => {
                        s.sent = true;
                        // The fields go, and one may have the keys: Escape
                        // still closes the sheet.
                        window.focus(&s.focus, cx);
                    }
                    Err(PackError::Offline | PackError::NoAnswer) => s.error = Some(CANT_REACH.into()),
                    Err(e) => s.error = Some(crate::packs_view::message(&e)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn label(s: impl Into<SharedString>) -> Div {
    div().text_size(px(shape::ui_caption())).text_color(color::muted_foreground()).child(s.into())
}

fn framed(id: &'static str, f: &Entity<TextField>, window: &Window, cx: &App) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px(px(10.))
        .py(px(7.))
        .rounded(px(shape::radius()))
        .bg(color::field())
        .border_1()
        .border_color(color::field_edge(color::border()))
        .map(|d| crate::design::text_field::ring(d, has_keys(f, window, cx)))
        .text_size(px(shape::ui_text()))
        .flex()
        .child(f.clone())
        .into_any_element()
}

/// A radio button and its words.
fn choice(id: &str, words: String, on: bool) -> Stateful<Div> {
    let sel = format!("report-reason-{id}");
    div()
        .id(SharedString::from(sel.clone()))
        .debug_selector(move || sel.clone())
        .min_h(px(30.))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(shape::ui_text()))
        .cursor_control()
        .child(
            div()
                .flex_none()
                .size(px(16.))
                .rounded_full()
                .border_1()
                .border_color(if on { color::primary() } else { color::muted_foreground() })
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(color::primary()))),
        )
        .child(words)
}

pub(crate) fn render_sheet(ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let s = ws.packs.report.as_ref()?;
    let view = window.viewport_size();
    let title = |t: &'static str| div().text_size(px(shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child(t);
    let card = dialog::alert_card("report-sheet", view)
        .w(px(WIDTH.min(f32::from(view.width) - 2. * dialog::MARGIN).max(0.)))
        .key_context(CONTEXT)
        .track_focus(&s.focus)
        .on_action(cx.listener(|ws, _: &CloseReport, window, cx| ws.close_report(window, cx)));
    let card = if s.sent {
        card.p(px(24.))
            .gap(px(12.))
            .child(title("Thank you"))
            .child(div().id("report-sent").debug_selector(|| "report-sent".into()).text_size(px(shape::ui_text())).child("We\u{2019}ll look at it and answer by email."))
            .child(div().flex().justify_end().child(button("report-done", "Done", Kind::Primary, true).on_click(cx.listener(|ws, _, window, cx| ws.close_report(window, cx)))))
    } else {
        let count = s.text.read(cx).text().chars().count();
        let reasons: Vec<AnyElement> = pack_report_reasons()
            .into_iter()
            .map(|r| {
                let id = r.id.clone();
                choice(&r.id, r.label, s.reason.as_deref() == Some(r.id.as_str())).on_click(cx.listener(move |ws, _, _, cx| ws.choose_report_reason(id.clone(), cx))).into_any_element()
            })
            .collect();
        let form_h = (dialog::card_size(view).1 - HEAD_AND_FOOT).max(0.);
        let ready = s.ready(cx);
        card.child(
            div()
                .px(px(24.))
                .pt(px(20.))
                .pb(px(12.))
                .border_b_1()
                .border_color(color::border())
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(title("Report this pack"))
                .child(
                    div()
                        .text_size(px(shape::ui_text()))
                        .text_color(color::muted_foreground())
                        .child(format!("{} We answer by email. The author never sees who reported it.", s.pack)),
                ),
        )
        .child(
            div()
                .id("report-form")
                .max_h(px(form_h))
                .overflow_y_scroll()
                .px(px(24.))
                .py(px(14.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(div().flex().flex_col().children(reasons))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(label("What we should know"))
                        .child(framed("report-text", &s.text, window, cx))
                        .when(count > MAX_REPORT_TEXT, |d| d.child(label(format!("That\u{2019}s {} characters too long.", count - MAX_REPORT_TEXT)).text_color(color::destructive()))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(label("Your email, for the answer"))
                        .child(framed("report-email", &s.email, window, cx))
                        .child(label("Kept only with the report, for 6 months.")),
                ),
        )
        .when_some(s.error.clone(), |d, e| {
            d.child(div().id("report-error").debug_selector(|| "report-error".into()).px(px(24.)).pb(px(8.)).text_size(px(shape::ui_text())).text_color(color::destructive()).child(e))
        })
        .child(
            div()
                .px(px(24.))
                .py(px(14.))
                .border_t_1()
                .border_color(color::border())
                .flex()
                .justify_end()
                .gap(px(10.))
                .child(button("report-cancel", "Cancel", Kind::Secondary, true).on_click(cx.listener(|ws, _, window, cx| ws.close_report(window, cx))))
                .child(
                    button("report-send", if s.sending { "Sending\u{2026}" } else { "Send Report" }, Kind::Primary, ready)
                        .when(ready, |d| d.on_click(cx.listener(|ws, _, window, cx| ws.send_report(window, cx)))),
                ),
        )
    };
    Some(
        dialog::backdrop()
            // Find packs, under it, gets none of its clicks.
            .occlude()
            // A click beside the sheet never throws away what was typed.
            .on_mouse_down(MouseButton::Left, cx.listener(|ws, _, window, cx| {
                if ws.packs.report.as_ref().is_some_and(|s| !s.sending && !s.holds_words(cx)) {
                    ws.close_report(window, cx);
                }
            }))
            .child(card)
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "packs_report_tests.rs"]
mod tests;
