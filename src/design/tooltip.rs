//! A text tooltip: `.tip("Chats", None)` on any element with an id
//! (`Tipped`), or `.tip("Back", key_of(&NavBack, cx))` to add the
//! shortcut, read from the bindings. Dark on light and light on dark
//! (shadcn's `primary` pair), radius 10, 12×6 padding, 12pt text.
//!
//! None shows while a menu is open in its window (`quiet`), nor one that
//! waited as its element was pressed. gpui itself goes only by whether the
//! pointer is on the element, which it still is with a menu open under it.

use super::{color, shape, text};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long the pointer rests on an element before its tooltip shows.
pub const DELAY: Duration = Duration::from_millis(500);

/// How late the wait may end (a busy moment): one that began just before a
/// press still counts as begun before it.
pub const LATE: Duration = Duration::from_millis(100);

/// The one way an element gets its tooltip: the words, the key beside
/// them (dimmed) when there is one, shown after `DELAY`.
pub trait Tipped: StatefulInteractiveElement {
    /// The tooltip, and `label` as the name VoiceOver speaks.
    fn tip(self, label: impl Into<SharedString>, key: Option<SharedString>) -> Self {
        let label = label.into();
        self.aria_label(label.clone()).tip_keeping_name(label, key)
    }

    /// The tooltip alone, for an element that has its own spoken name
    /// (`aria_label`).
    fn tip_keeping_name(self, label: impl Into<SharedString>, key: Option<SharedString>) -> Self {
        let label = label.into();
        self.capture_any_mouse_down(pressed)
            .tooltip(move |window, cx| {
                let gone = just_pressed(window, cx);
                cx.new(|_| Tip { label: label.clone(), key: key.clone(), gone }).into()
            })
            .tooltip_show_delay(DELAY)
    }

    /// A tooltip of any length (a web address): it wraps. The element
    /// keeps its own spoken name.
    fn tip_wrapped(self, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        self.capture_any_mouse_down(pressed)
            .tooltip(move |window, cx| {
                let gone = just_pressed(window, cx);
                cx.new(|_| Wrapped { label: label.clone(), gone }).into()
            })
            .tooltip_show_delay(DELAY)
    }
}

impl<E: StatefulInteractiveElement> Tipped for E {}

thread_local! {
    /// How many menus are open in each window.
    static MENUS: RefCell<HashMap<WindowId, usize>> = RefCell::new(HashMap::new());
    /// The last press on an element with a tooltip.
    static PRESSED: Cell<Option<(WindowId, Instant)>> = const { Cell::new(None) };
}

fn pressed(_: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    PRESSED.set(Some((window.window_handle().window_id(), cx.background_executor().now())));
}

/// A tooltip that shows now began its wait before the last press: that
/// press was in this window, and about `DELAY` ago at most.
fn just_pressed(window: &Window, cx: &App) -> bool {
    PRESSED.get().is_some_and(|(w, at)| w == window.window_handle().window_id() && cx.background_executor().now().saturating_duration_since(at) < DELAY + LATE)
}

/// A menu that's open, from its first frame to its last.
struct Open(WindowId);

impl Drop for Open {
    fn drop(&mut self) {
        MENUS.with(|m| {
            let mut m = m.borrow_mut();
            if let Some(n) = m.get_mut(&self.0) {
                *n -= 1;
                if *n == 0 {
                    m.remove(&self.0);
                }
            }
        });
    }
}

/// The menu `id` is drawn in this frame: no tooltip shows in its window,
/// however it was opened, until it's gone. (`Popover` calls it.)
pub fn quiet(id: &ElementId, window: &mut Window, cx: &mut App) {
    window.use_keyed_state(SharedString::from(format!("no-tips-{id}")), cx, |window, _| {
        let w = window.window_handle().window_id();
        MENUS.with(|m| *m.borrow_mut().entry(w).or_default() += 1);
        Open(w)
    });
}

/// `quiet` as a child, for a menu that isn't a `Popover`.
#[derive(IntoElement)]
pub struct Quiet(pub &'static str);

impl RenderOnce for Quiet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        quiet(&self.0.into(), window, cx);
        div().absolute().size_0()
    }
}

/// `gone`: it doesn't show any more, also once the menu has closed, until
/// the pointer comes again.
fn is_gone(gone: &mut bool, window: &Window) -> bool {
    *gone |= MENUS.with(|m| m.borrow().contains_key(&window.window_handle().window_id()));
    *gone
}

#[cfg(test)]
thread_local! {
    static SHOWN: std::cell::RefCell<Option<(String, Option<String>)>> = const { std::cell::RefCell::new(None) };
}

/// The words and key of the tooltip drawn last, for the tests.
#[cfg(test)]
pub fn last_shown() -> Option<(String, Option<String>)> {
    SHOWN.with(|s| s.borrow().clone())
}

/// Forgets it, before a test's next hover.
#[cfg(test)]
pub fn forget_shown() {
    SHOWN.with(|s| *s.borrow_mut() = None);
}

/// A label of any length (a web address): it wraps.
struct Wrapped {
    label: SharedString,
    gone: bool,
}

impl Render for Wrapped {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let gone = is_gone(&mut self.gone, window);
        div().when(!gone, |d| d.child(bubble(self.label.clone()).debug_selector(|| "tooltip".into()).whitespace_normal().max_w(px(420.))))
    }
}

struct Tip {
    label: SharedString,
    key: Option<SharedString>,
    gone: bool,
}

/// The tooltip's look, for one placed by hand (a link's URL in the
/// editor, where the element under the pointer is a text run).
pub fn bubble(label: impl Into<SharedString>) -> Div {
    div()
        .px(px(shape::tip_px()))
        .py(px(shape::tip_py()))
        .rounded(px(shape::tip_r()))
        .bg(color::tooltip())
        .text_color(color::tooltip_foreground())
        .text_size(px(text::XS))
        .line_height(px(text::XS_LINE))
        .whitespace_nowrap()
        .child(label.into())
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if is_gone(&mut self.gone, window) {
            return div();
        }
        #[cfg(test)]
        SHOWN.with(|s| *s.borrow_mut() = Some((self.label.to_string(), self.key.as_ref().map(|k| k.to_string()))));
        div()
            .debug_selector(|| "tooltip".into())
            .px(px(shape::tip_px()))
            .py(px(shape::tip_py()))
            .rounded(px(shape::tip_r()))
            .bg(color::tooltip())
            .text_color(color::tooltip_foreground())
            .text_size(px(text::XS))
            .line_height(px(text::XS_LINE))
            .whitespace_nowrap()
            .flex()
            .gap(px(8.))
            .child(self.label.clone())
            .children(
                self.key
                    .clone()
                    .map(|k| div().text_color(color::tooltip_key()).child(k)),
            )
    }
}

#[cfg(test)]
#[path = "tooltip_tests.rs"]
pub(crate) mod tests;
