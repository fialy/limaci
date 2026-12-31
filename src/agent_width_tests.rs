//! How wide the AI panel is: 400 at least, and to start with; what's
//! beside it makes way (`narrow`).

use crate::agent_panel::{AGENT_MAX_W, AGENT_MIN_W, EDITOR_MIN_W};
use crate::app::Workspace;
use crate::persistence;
use crate::theme::Layout;
use gpui::{Entity, Modifiers, MouseButton, MouseDownEvent, TestAppContext, VisualTestContext, point, px, size};

/// Both looks put back, also after a failure.
struct Floating;
impl Drop for Floating {
    fn drop(&mut self) {
        crate::theme::set_layout(Layout::Floating);
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    ws.update(cx, |ws, _| {
        (ws.sidebar_width, ws.right_width) = (240., 240.);
        (ws.sidebar_open, ws.agent_open) = (true, true);
    });
    show(&ws, Layout::Floating, 1512., false, cx);
    (ws, cx)
}

fn next(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn show(ws: &Entity<Workspace>, layout: Layout, w: f32, list: bool, cx: &mut VisualTestContext) {
    crate::theme::set_layout(layout);
    ws.update(cx, |ws, cx| {
        ws.subtree_open = list;
        cx.notify();
    });
    cx.simulate_resize(size(px(w), px(800.)));
    next(cx);
}

fn w(at: &'static str, cx: &mut VisualTestContext) -> f32 {
    f32::from(cx.debug_bounds(at).unwrap_or_else(|| panic!("{at} is drawn")).size.width)
}

/// The panel and the note, as drawn.
fn both(cx: &mut VisualTestContext) -> (f32, f32) {
    (w("agent-panel", cx), w("note-sheet", cx))
}

fn saved() -> Option<String> {
    persistence::read_meta("agent.width")
}

/// The window's width in the list of windows, written a second later.
fn listed(cx: &mut VisualTestContext) -> f64 {
    cx.executor().advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let list: serde_json::Value = serde_json::from_str(&persistence::read_meta(crate::window_list::KEY).expect("written")).unwrap();
    list[0]["agent_width"].as_f64().unwrap()
}

fn chosen(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> f32 {
    ws.read_with(cx, |ws, _| ws.agent_width)
}

/// The panel's edge pressed, moved by `by` in a few steps, and let go.
fn drag(by: f32, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds("agent-resize").unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    for part in [0.5, 1.] {
        cx.simulate_mouse_move(at + point(px(by * part), px(0.)), MouseButton::Left, Modifiers::none());
        next(cx);
    }
    cx.simulate_mouse_up(at + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
    next(cx);
}

/// Whether the sidebar and the list are on screen.
fn shown(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, bool) {
    ws.read_with(cx, |ws, _| (ws.fit().sidebar, ws.fit().list))
}

fn split(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        let note = ws.current.unwrap();
        ws.split_with(note, crate::app::panes::Side::Right, window, cx);
    });
    next(cx);
}

#[gpui::test]
fn one_note_beside_it(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-one");
    let _back = Floating;
    let (ws, cx) = open(cx);
    for (layout, at, list, note, left) in [
        (Layout::Floating, 1728., false, 1072., (true, false)),
        (Layout::Floating, 1512., false, 856., (true, false)),
        (Layout::Floating, 1512., true, 616., (true, true)),
        (Layout::Floating, 1280., true, 384., (true, true)),
        (Layout::Floating, 1000., false, 576., (false, false)),
        (Layout::Floating, 1000., true, 576., (false, false)),
        (Layout::Floating, 784., true, 360., (false, false)),
        (Layout::Flat, 1512., false, 872., (true, false)),
        (Layout::Flat, 1512., true, 632., (true, true)),
        (Layout::Flat, 1280., true, 400., (true, true)),
        (Layout::Flat, 1000., true, 360., (false, true)),
        (Layout::Flat, 760., true, 360., (false, false)),
    ] {
        show(&ws, layout, at, list, cx);
        assert_eq!((both(cx), shown(&ws, cx)), ((400., note), left), "{layout:?} {at}, the list open: {list}");
    }
    // Under that it's alone, and fills the window: only then is it under 400.
    for (layout, at, want) in [(Layout::Floating, 783., 767.), (Layout::Floating, 480., 464.), (Layout::Floating, 400., 384.), (Layout::Flat, 759., 759.), (Layout::Flat, 390., 390.)] {
        show(&ws, layout, at, true, cx);
        assert_eq!(w("agent-panel", cx), want, "{layout:?} {at}");
        assert!(cx.debug_bounds("note-sheet").is_none());
    }
    assert_eq!((chosen(&ws, cx), saved()), (400., None), "nothing chosen, nothing saved");
}

/// Two notes side by side: the panel, the left one and the right one (the
/// split between them has its 7 points on the right).
#[gpui::test]
fn two_notes_beside_it(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-two");
    let _back = Floating;
    let (ws, cx) = open(cx);
    split(&ws, cx);
    for (layout, list, want) in [
        (Layout::Floating, false, (400., 428., 421.)),
        (Layout::Floating, true, (400., 308., 301.)),
        (Layout::Flat, false, (400., 436., 429.)),
        (Layout::Flat, true, (400., 316., 309.)),
    ] {
        show(&ws, layout, 1512., list, cx);
        assert_eq!((w("agent-panel", cx), w("pane-0", cx), w("pane-1", cx)), want, "{layout:?}, the list open: {list}");
        assert_eq!(shown(&ws, cx), (true, list));
    }
}

/// Each border, one point below it and on it: what goes, goes once, and
/// the panel is as wide on both sides.
#[gpui::test]
fn whats_beside_it_goes_at_its_border(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-borders");
    let _back = Floating;
    let (ws, cx) = open(cx);
    // (all of it, the sidebar gone, then the list), with the list open; and
    // the sidebar with the list closed.
    let borders = [
        (Layout::Floating, [(1256., 1024., 1016.), (1503., 1271., 1263.), (1810., 1578., 1570.)]),
        (Layout::Flat, [(1240., 1000., 1000.), (1487., 1247., 1247.), (1794., 1554., 1554.)]),
    ];
    for columns in 0..3 {
        if columns > 0 {
            split(&ws, cx);
        }
        for (layout, of) in borders {
            let (all, two, side) = of[columns];
            for (list, at, want) in [
                (true, all, (true, true)),
                (true, all - 1., (false, true)),
                (true, two, (false, true)),
                (true, two - 1., (false, false)),
                (false, side, (true, false)),
                (false, side - 1., (false, false)),
            ] {
                show(&ws, layout, at, list, cx);
                assert_eq!((shown(&ws, cx), w("agent-panel", cx)), (want, 400.), "{layout:?} {at}, {} notes, the list open: {list}", columns + 1);
            }
            // However many notes there are, it covers them at the same width.
            let least = if layout == Layout::Flat { 760. } else { 784. };
            show(&ws, layout, least, true, cx);
            assert_eq!(both(cx), (400., 360.));
            show(&ws, layout, least - 1., true, cx);
            assert!(cx.debug_bounds("note-sheet").is_none());
        }
    }
}

/// Opening a split may take the sidebar away, closing it brings it back;
/// the panel stays as it is.
#[gpui::test]
fn a_split_takes_the_sidebar_and_gives_it_back(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-split");
    let _back = Floating;
    let (ws, cx) = open(cx);
    show(&ws, Layout::Floating, 1400., true, cx);
    assert_eq!((shown(&ws, cx), w("agent-panel", cx)), ((true, true), 400.));
    split(&ws, cx);
    assert_eq!((shown(&ws, cx), w("agent-panel", cx)), ((false, true), 400.));
    let id = ws.read_with(cx, |ws, _| ws.panes.focused);
    ws.update_in(cx, |ws, window, cx| ws.close_pane(id, window, cx));
    next(cx);
    assert_eq!((shown(&ws, cx), w("agent-panel", cx)), ((true, true), 400.));
    assert!(ws.read_with(cx, |ws, _| ws.sidebar_open), "still as chosen");
}

/// Any panel's edge, dragged as far as it goes either way: what's shown
/// stays all the while, and no panel or note goes under its least.
#[gpui::test]
fn no_drag_takes_another_panel_away(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-no-loss");
    let _back = Floating;
    let (ws, cx) = open(cx);
    for columns in [1, 2] {
        if columns == 2 {
            split(&ws, cx);
        }
        for layout in [Layout::Floating, Layout::Flat] {
            for (at, list) in [(1512., true), (1300., true), (1300., false), (1100., true), (900., true)] {
                for edge in ["agent-resize", "sidebar-resize", "right-resize"] {
                    ws.update(cx, |ws, cx| {
                        (ws.sidebar_width, ws.right_width) = (240., 240.);
                        ws.reset_agent_width(cx);
                    });
                    show(&ws, layout, at, list, cx);
                    let Some(b) = cx.debug_bounds(edge) else { continue };
                    let (from, was) = (b.center(), shown(&ws, cx));
                    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
                    for by in [-30., -500., 500., 30., 0.] {
                        cx.simulate_mouse_move(from + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
                        next(cx);
                        let what = format!("{layout:?} {at}, {columns} notes, {edge} by {by}");
                        let (ai, notes) = both(cx);
                        assert!((AGENT_MIN_W..=AGENT_MAX_W).contains(&ai), "{what}: {ai}");
                        let least = if columns == 2 && (was.0 || was.1) { 607. } else { EDITOR_MIN_W };
                        assert!(notes >= least, "{what}: {notes}");
                        let now = shown(&ws, cx);
                        assert!((now.0 || !was.0) && (now.1 || !was.1), "{what}: {was:?} {now:?}");
                    }
                    cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
                    next(cx);
                }
            }
        }
    }
}

/// The split's own divider moves the notes only.
#[gpui::test]
fn the_splits_divider_moves_no_panel(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-split-drag");
    let _back = Floating;
    let (ws, cx) = open(cx);
    split(&ws, cx);
    for width in [400., 450.] {
        ws.update(cx, |ws, _| ws.agent_width = width);
        show(&ws, Layout::Floating, 1728., false, cx);
        let left = w("pane-0", cx);
        let d = cx.debug_bounds("pane-divider-1").unwrap().center();
        cx.simulate_mouse_down(d, MouseButton::Left, Modifiers::none());
        for by in [-20., -60., 40.] {
            cx.simulate_mouse_move(d + point(px(by), px(0.)), MouseButton::Left, Modifiers::none());
            next(cx);
            assert_eq!(w("agent-panel", cx), width, "{by}");
            assert_ne!(w("pane-0", cx), left, "{by}: the notes do move");
        }
        cx.simulate_mouse_move(d, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(d, MouseButton::Left, Modifiers::none());
        next(cx);
    }
}

#[gpui::test]
fn dragged_it_keeps_its_width(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-dragged");
    let _back = Floating;
    let (ws, cx) = open(cx);
    for layout in [Layout::Floating, Layout::Flat] {
        ws.update(cx, |ws, cx| ws.reset_agent_width(cx));
        show(&ws, layout, 1512., false, cx);
        drag(-100., cx);
        assert_eq!(w("agent-panel", cx), 500., "{layout:?}");
        assert_eq!((chosen(&ws, cx), saved().as_deref(), listed(cx)), (500., Some("500"), 500.));
        show(&ws, layout, 1728., false, cx);
        assert_eq!(w("agent-panel", cx), 500., "{layout:?}: as wide in a wider window");
        // Narrower: the note keeps its least, and only that.
        show(&ws, layout, 1050., false, cx);
        let (ai, note) = both(cx);
        assert_eq!(note, EDITOR_MIN_W, "{layout:?}");
        assert!((AGENT_MIN_W..500.).contains(&ai));
        show(&ws, layout, 1512., false, cx);
        assert_eq!(w("agent-panel", cx), 500., "{layout:?}: back as chosen");
        // Its least, and its most.
        drag(400., cx);
        assert_eq!((w("agent-panel", cx), saved().as_deref(), listed(cx)), (400., Some("400"), 400.));
        drag(-400., cx);
        assert_eq!((w("agent-panel", cx), saved().as_deref(), listed(cx)), (640., Some("640"), 640.));
    }
}

/// A chosen width wider than the window has room for: the drag begins at
/// the edge on screen.
#[gpui::test]
fn a_drag_starts_from_the_drawn_width(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-from-drawn");
    let _back = Floating;
    let (ws, cx) = open(cx);
    for layout in [Layout::Floating, Layout::Flat] {
        ws.update(cx, |ws, _| ws.agent_width = 600.);
        show(&ws, layout, 1100., false, cx);
        let ai = w("agent-panel", cx);
        assert!(ai < 600.);
        drag(30., cx);
        assert_eq!(w("agent-panel", cx), ai - 30., "{layout:?}: it follows the pointer from the first point");
    }
}

/// A press on the edge, with the pointer still or only up and down, isn't
/// a choice.
#[gpui::test]
fn a_press_that_doesnt_move_chooses_nothing(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-press");
    let _back = Floating;
    let (ws, cx) = open(cx);
    for layout in [Layout::Floating, Layout::Flat] {
        for width in [400., 600.] {
            show(&ws, layout, 1100., false, cx);
            ws.update(cx, |ws, _| ws.agent_width = width);
            next(cx);
            let ai = w("agent-panel", cx);
            let at = cx.debug_bounds("agent-resize").unwrap().center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_move(at + point(px(0.), px(9.)), MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(at + point(px(0.), px(9.)), MouseButton::Left, Modifiers::none());
            next(cx);
            assert_eq!((w("agent-panel", cx), chosen(&ws, cx), saved()), (ai, width, None), "{layout:?}");
            assert!(ws.read_with(cx, |ws, _| ws.agent_drag.is_none()));
        }
    }
}

#[gpui::test]
fn a_double_click_goes_back_to_400(cx: &mut TestAppContext) {
    let _held = persistence::held_test_dir("agent-width-double");
    let _back = Floating;
    let (ws, cx) = open(cx);
    for layout in [Layout::Floating, Layout::Flat] {
        show(&ws, layout, 1512., false, cx);
        drag(-100., cx);
        assert_eq!((chosen(&ws, cx), listed(cx)), (500., 500.));
        let at = cx.debug_bounds("agent-resize").unwrap().center();
        cx.simulate_click(at, Modifiers::none());
        cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::none(), button: MouseButton::Left, click_count: 2, first_mouse: false });
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        next(cx);
        assert_eq!((w("agent-panel", cx), chosen(&ws, cx), saved().as_deref()), (400., 400., Some("400")), "{layout:?}");
        assert_eq!(listed(cx), 400.);
    }
}
