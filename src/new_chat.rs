//! An empty chat with an AI that's there: the snail of the welcome page,
//! standing still, and one question, in the middle of the free room (the
//! owner, 2026-12-31). Under it, what he worked on last. While the AI is
//! missing or none is chosen, the panel says that instead
//! (`agent_panel::empty_state`, `ai_first`).

use crate::app::Workspace;
use crate::design::{Pointer, color, icon, shape};
use crate::snail_garden::{self, STILL};
use gpui::*;
use learning_skills_core::DocId;
use std::rc::Rc;

pub const QUESTION: &str = "What shall we work on?";
const GO_ON: &str = "Go on with";
pub const USE_VOICE: &str = "Use your voice";
/// The snail's width.
const SNAIL: f32 = 96.;
/// The most rows under the question.
const ROWS: usize = 3;
/// The rows' place among the panel's stops (`Sent::chip_focus`).
const ROWS_AT: usize = 10;
const VOICE_AT: usize = 15;

/// The snail, `wide`, in the look of the day or the night. A picture
/// beside the words, so VoiceOver isn't told of it.
pub fn snail(wide: f32) -> impl IntoElement {
    thread_local! {
        /// Its shapes by day and by night: always the same ones.
        static SHAPES: [Rc<Vec<snail_garden::Shape>>; 2] = [false, true].map(|night| Rc::new(snail_garden::still(night)));
    }
    let shapes = SHAPES.with(|s| s[usize::from(crate::theme::dark())].clone());
    let k = f64::from(wide) / STILL.0;
    div()
        .debug_selector(|| "agent-snail".into())
        .flex_none()
        .w(px(wide))
        .h(px((STILL.1 * k) as f32))
        .child(canvas(|_, _, _| (), move |b, _, window, _| crate::snail_garden_paint::paint(&shapes, k, b.origin, window)).size_full())
}

pub fn heading(words: &'static str) -> Div {
    div().text_center().text_size(px(18.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(words)
}

/// What's in the middle of an empty chat.
pub fn middle(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    if crate::first_steps::is_new(ws, cx) {
        return crate::first_steps::welcome(ws, cx);
    }
    let rows = recent(ws, cx);
    div()
        .debug_selector(|| "agent-new-chat".into())
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .py(px(12.))
        .child(snail(SNAIL))
        .child(heading(QUESTION).debug_selector(|| "agent-question".into()))
        .children((!rows.is_empty()).then(|| {
            div()
                .debug_selector(|| "agent-go-on".into())
                .w_full()
                .max_w(px(360.))
                .flex()
                .flex_col()
                .child(div().px(px(10.)).pb(px(2.)).text_size(px(shape::ui_caption())).line_height(px(16.)).text_color(color::muted_foreground()).child(GO_ON))
                .children(rows.into_iter().enumerate().map(|(i, r)| row(ws, i, r, cx)))
        }))
        .children(is_the_first(ws, cx).then(|| use_your_voice(ws, cx)))
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Note(DocId),
    Chat(i64),
}

/// Something he worked on: what a click opens, its title, and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Recent {
    open: Open,
    title: String,
    kind: String,
}

/// How many of `notes` and `chats` to show: two notes and a chat, and more
/// of the one kind where the other is short.
fn share(notes: usize, chats: usize) -> (usize, usize) {
    let c = chats.min(ROWS - notes.min(2));
    (notes.min(ROWS - c), c)
}

/// The notes opened last and the newest chat. Not the note that's open, a
/// deleted one, or one locked from the AI, as the sidebar's badges have it:
/// this is asked at every draw, and only he sees it (nothing is sent).
fn recent(ws: &Workspace, cx: &App) -> Vec<Recent> {
    let (lib, chat) = (ws.lib(cx), ws.chat.read(cx));
    let mut locked = std::collections::HashSet::new();
    crate::persistence::with_conn(|c| locked = crate::ai_lock_ui::locked_in(c));
    let notes: Vec<DocId> = ws.search.recent.iter().filter(|&id| ws.current != Some(id) && lib.contains(id) && !locked.contains(&id)).take(ROWS).collect();
    let chats: Vec<_> = ws.sh(cx).chats.iter().filter(|c| chat.current_chat != Some(c.id)).take(ROWS).collect();
    let (n, c) = share(notes.len(), chats.len());
    let now = crate::persistence::now();
    let notes = notes.into_iter().take(n).map(|id| Recent { open: Open::Note(id), title: crate::search_overlay::title_of(lib, id), kind: "Note".into() });
    notes.chain(chats.into_iter().take(c).map(|c| Recent { open: Open::Chat(c.id), title: chat.shown_title(c), kind: format!("Chat, {}", day(c.updated, now)) })).collect()
}

/// "today", "yesterday" or the date.
fn day(t: i64, now: i64) -> String {
    let when = crate::ai_panel_header::when(t, now);
    ["Today", "Yesterday"].into_iter().find(|d| when.starts_with(d)).map_or(when, str::to_lowercase)
}

thread_local! {
    /// The keys went to a stop: it brings itself into view (`in_view`).
    static MOVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tab or an arrow moved the keys.
pub fn keys_moved() {
    MOVED.with(|m| m.set(true));
}

/// In a stop of the middle, which has to be `relative`: in a low window the
/// chat scrolls to it when the keys come to it.
pub fn in_view(ws: &Workspace, stop: usize, cx: &App) -> impl IntoElement + use<> {
    let (focus, scroll) = (ws.sent.chip_focus(stop, cx), ws.agent_scroll.clone());
    canvas(
        move |b, window, _| {
            if !focus.is_focused(window) || !MOVED.with(|m| m.replace(false)) {
                return;
            }
            let (room, at) = (scroll.bounds(), scroll.offset());
            let by = (room.top() - b.top()).max(px(0.)) + (room.bottom() - b.bottom()).min(px(0.));
            if by != px(0.) {
                scroll.set_offset(point(at.x, at.y + by));
                // Drawn on the next frame: `refresh` does nothing in this one.
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A click opens it; nothing is sent.
fn row(ws: &Workspace, i: usize, r: Recent, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let open = r.open;
    let picture = match open {
        Open::Note(_) => "file-text",
        Open::Chat(_) => "message-circle",
    };
    div()
        .id(("agent-recent", i))
        .debug_selector(move || format!("agent-recent-{i}"))
        .track_focus(&ws.sent.chip_focus(ROWS_AT + i, cx))
        .role(Role::Button)
        .aria_label(format!("{}. {}", r.title, r.kind))
        .relative()
        .child(in_view(ws, ROWS_AT + i, cx))
        .h(px(36.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .cursor_control()
        .hover(|d| d.bg(color::hover_on_ai()))
        .focus_visible(|d| d.bg(color::hover_on_ai()))
        .child(icon(picture, 16., color::muted_foreground()))
        .child(div().flex_1().min_w_0().truncate().text_size(px(shape::ui_text())).text_color(color::foreground()).child(r.title))
        .child(div().flex_none().text_size(px(shape::ui_caption())).text_color(color::muted_foreground()).child(r.kind))
        // Return and Space are clicks too, GPUI's own.
        .on_click(cx.listener(move |ws, _, window, cx| match open {
            Open::Note(id) => ws.open(id, window, cx),
            Open::Chat(id) => ws.open_chat(id, window, cx),
        }))
}

/// Nobody asked an AI here before: no saved chats.
fn is_the_first(ws: &Workspace, cx: &App) -> bool {
    ws.sh(cx).chats.is_empty()
}

/// To the Help page, small and quiet; only in the very first chat.
fn use_your_voice(ws: &Workspace, cx: &mut Context<Workspace>) -> Stateful<Div> {
    div()
        .id("agent-use-voice")
        .debug_selector(|| "agent-use-voice".into())
        .track_focus(&ws.sent.chip_focus(VOICE_AT, cx))
        .role(Role::Button)
        .aria_label(USE_VOICE)
        .relative()
        .child(in_view(ws, VOICE_AT, cx))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(shape::radius_small()))
        .text_size(px(shape::ui_small()))
        .text_color(color::muted_foreground())
        .cursor_control()
        .hover(|d| d.bg(color::hover_on_ai()))
        .focus_visible(|d| d.bg(color::hover_on_ai()))
        .child(USE_VOICE)
        .on_click(cx.listener(|ws, _, window, cx| ws.show_settings(Some(crate::settings_overlay::Section::Help), window, cx)))
}

/// Nothing said yet, and an AI that can be asked: the middle is there.
fn is_there(ws: &Workspace, cx: &App) -> bool {
    let chat = ws.chat.read(cx);
    chat.provider != crate::app::Provider::Nobody
        && chat.agent_log.iter().all(crate::chat_lines::hidden)
        && crate::helper_check::shown(&ws.helper, chat.provider).send_blocked().is_none()
}

/// The stops that are one under the other in the room: the AIs to choose
/// from, or the rows. The arrows go through them (`ai_first::arrow`).
pub fn list_stops(ws: &Workspace, cx: &App) -> Vec<usize> {
    if !is_there(ws, cx) {
        (0..crate::ai_first::stops(ws, cx)).collect()
    } else if crate::first_steps::is_new(ws, cx) {
        Vec::new()
    } else {
        (0..recent(ws, cx).len()).map(|i| ROWS_AT + i).collect()
    }
}

/// The panel's own buttons that Tab reaches, top to bottom, each by its
/// number in `Sent::chip_focus`.
pub fn stops(ws: &Workspace, cx: &App) -> Vec<usize> {
    let mut all = list_stops(ws, cx);
    let (there, new) = (is_there(ws, cx), crate::first_steps::is_new(ws, cx));
    all.extend((there && !new && is_the_first(ws, cx)).then_some(VOICE_AT));
    all.extend(crate::first_steps::stops(ws, there && new, cx));
    all.extend(crate::ai_first::where_stops(ws, cx));
    all
}

#[cfg(test)]
#[path = "new_chat_tests.rs"]
pub(crate) mod tests;
