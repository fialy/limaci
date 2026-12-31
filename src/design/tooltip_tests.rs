//! No hint over an open menu (`quiet`), nor after a press.

use super::{DELAY, LATE, Quiet, Tipped};
use crate::design::menu::{MenuItem, Popover};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
// (gpui's glob brings its own `test`.)
use std::prelude::v1::test;

/// A button that opens a menu under it, one that opens nothing, and one
/// whose hint wraps.
struct Buttons {
    menu: bool,
    by_hand: bool,
}

impl Render for Buttons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id: &'static str| div().id(id).debug_selector(move || id.into()).size(px(40.));
        div()
            .size_full()
            .child(button("opens").tip("Opens", None).on_click(cx.listener(|b, _, _, cx| {
                b.menu = !b.menu;
                cx.notify();
            })))
            .child(button("plain").tip("Plain", None))
            .child(button("long").tip_wrapped("Long"))
            .when(self.menu, |d| {
                let pop = Popover::new("a-menu").debug_selector(|| "a-menu".into()).child(MenuItem::new("a-row", "A row"));
                d.child(deferred(anchored().position(point(px(100.), px(100.))).child(pop)))
            })
            .when(self.by_hand, |d| d.child(Quiet("by-hand")))
    }
}

fn hover(cx: &mut VisualTestContext, id: &'static str) {
    let at = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is drawn")).center();
    // (Never twice at one point: a real pointer moves.)
    cx.simulate_mouse_move(at + point(px(1.), px(1.)), None, Modifiers::none());
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
}

fn wait(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(DELAY + LATE);
    cx.run_until_parked();
}

fn away(cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(point(px(400.), px(700.)), None, Modifiers::none());
    cx.run_until_parked();
}

fn hint(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("tooltip").is_some()
}

fn press(cx: &mut VisualTestContext, id: &'static str) {
    let at = cx.debug_bounds(id).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

/// The button `id` opens `menu`: its hint goes at the press, stays away
/// with the pointer still moving on the button, and shows again once
/// `close` has closed it and the pointer comes back. One that still waits
/// as the button is pressed never shows.
pub(crate) fn opens_without_its_hint(cx: &mut VisualTestContext, id: &'static str, menu: &'static str, close: impl Fn(&mut VisualTestContext)) {
    for waited in [true, false] {
        away(cx);
        wait(cx);
        hover(cx, id);
        if waited {
            wait(cx);
            assert!(hint(cx), "{id}: its hint");
        }
        press(cx, id);
        assert!(cx.debug_bounds(menu).is_some(), "{id} opened {menu}");
        assert!(!hint(cx), "{id}: gone at the press");
        wait(cx);
        assert!(!hint(cx), "{id}: the one that waited too");
        hover(cx, id);
        wait(cx);
        assert!(cx.debug_bounds(menu).is_some() && !hint(cx), "{id}: none while it's open");
        close(cx);
        assert!(cx.debug_bounds(menu).is_none(), "{menu} closed");
    }
    away(cx);
    hover(cx, id);
    wait(cx);
    assert!(hint(cx), "{id}: again after it");
    away(cx);
}

fn open(cx: &mut TestAppContext) -> (Entity<Buttons>, &mut VisualTestContext) {
    cx.update(crate::design::menu::init);
    let (b, cx) = cx.add_window_view(|_, _| Buttons { menu: false, by_hand: false });
    cx.run_until_parked();
    (b, cx)
}

fn set(b: &Entity<Buttons>, menu: bool, by_hand: bool, cx: &mut VisualTestContext) {
    b.update(cx, |b, cx| {
        (b.menu, b.by_hand) = (menu, by_hand);
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_button_s_hint_goes_with_its_menu(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (b, cx) = open(cx);
    opens_without_its_hint(cx, "opens", "a-menu", |cx| set(&b, false, false, cx));
}

/// Opened without a press (by a key), over a hint that shows or waits: it
/// goes, whichever button it's of, and stays away till the pointer comes
/// again. The same for a menu that isn't a `Popover`.
#[gpui::test]
fn a_menu_opened_by_a_key_ends_the_hints(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (b, cx) = open(cx);
    for (id, by_hand) in [("plain", false), ("long", false), ("plain", true)] {
        for waits in [false, true] {
            hover(cx, id);
            if !waits {
                wait(cx);
                assert!(hint(cx), "{id}");
            }
            set(&b, !by_hand, by_hand, cx);
            assert!(!hint(cx), "{id}: gone");
            wait(cx);
            assert!(!hint(cx), "{id}: stays away");
            set(&b, false, false, cx);
            away(cx);
        }
        hover(cx, id);
        wait(cx);
        assert!(hint(cx), "{id}: the pointer came again");
        away(cx);
    }
}

/// A menu in one window leaves another window's hints alone.
#[gpui::test]
fn another_window_keeps_its_hints(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let mut second = cx.clone();
    let (b, cx) = open(cx);
    let (_other, ocx) = open(&mut second);
    set(&b, true, false, cx);
    hover(ocx, "plain");
    wait(ocx);
    assert!(hint(ocx));
}

/// A hint that waits as a button is pressed doesn't show, whatever the
/// press does; once the pointer comes again, it does.
#[gpui::test]
fn a_press_ends_a_hint_that_waits(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_b, cx) = open(cx);
    for id in ["plain", "long"] {
        hover(cx, id);
        cx.executor().advance_clock(DELAY / 2);
        press(cx, id);
        wait(cx);
        assert!(!hint(cx), "{id}");
        away(cx);
        hover(cx, id);
        wait(cx);
        assert!(hint(cx), "{id}: again");
        away(cx);
    }
}
