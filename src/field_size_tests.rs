//! The message field's height: one line, and more with its text.

use super::*;
use crate::chat::RunEvent;
use gpui::{Entity, TestAppContext, VisualTestContext};
// `gpui::*` has a `test` of its own.
use std::prelude::v1::test;

/// A window with the panel open, the keys not in its field.
fn open<'a>(cx: &'a mut TestAppContext, still: bool) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        cx.set_reduce_motion(still);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1400.), px(900.)));
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    keys(&ws, false, cx);
    (ws, cx)
}

fn keys(ws: &Entity<Workspace>, on: bool, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        if on {
            ws.agent_keys_to_field(window, cx);
        } else {
            window.blur(cx);
        }
        cx.notify();
    });
    cx.run_until_parked();
}

fn write(ws: &Entity<Workspace>, lines: usize, cx: &mut VisualTestContext) {
    let text = (1..=lines).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    ws.update(cx, |ws, cx| ws.set_agent_text(&text, cx));
    cx.run_until_parked();
}

/// The box's height, its 1pt border included.
fn tall(cx: &mut VisualTestContext) -> f32 {
    f32::from(cx.debug_bounds("agent-composer").expect("the box").size.height)
}

/// `ms` later, one frame.
fn frame(ms: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

/// A chat longer than the panel.
fn long_chat(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.agent_log = (0..60).map(|i| crate::agent_panel::Line::System(format!("SYNC TEST line {i}"))).collect();
            cx.notify();
        });
        ws.agent_scroll.scroll_to_bottom();
        cx.notify();
    });
    cx.run_until_parked();
}

fn to_go(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> f32 {
    ws.read_with(cx, |ws, _| f32::from(ws.agent_scroll.max_offset().y + ws.agent_scroll.offset().y))
}

#[test]
fn one_line_at_least_and_ten_at_most() {
    assert_eq!([0, 1, 2, 3, 10, 11, 40].map(|rows| lines(rows, 99)), [1, 1, 2, 3, 10, 10, 10]);
    assert_eq!((lines(8, 5), lines(3, 2), lines(1, 0)), (5, 2, 1), "never more than there's room for, never none");
}

/// With the keys or without, the same height.
#[gpui::test]
fn it_is_one_line_and_then_as_tall_as_its_text(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("field-size");
    let (ws, cx) = open(cx, true);
    for w in [crate::agent_panel::AGENT_MIN_W, crate::agent_panel::AGENT_MAX_W] {
        ws.update_in(cx, |ws, window, _| ws.set_agent_width(w, window, false));
        for (lines, h) in [(0, 76.), (1, 76.), (2, 96.), (3, 116.), (10, 256.), (11, 256.), (0, 76.)] {
            write(&ws, lines, cx);
            for on in [true, false, true] {
                keys(&ws, on, cx);
                assert_eq!(tall(cx), h, "{lines} lines, keys {on}, {w}");
            }
        }
        // Its buttons are at its foot whatever its height.
        let (card, mic) = (cx.debug_bounds("agent-composer").unwrap(), cx.debug_bounds("agent-mic").unwrap());
        assert_eq!(f32::from(card.bottom() - mic.bottom()), 8.);
    }
}

#[gpui::test]
fn in_a_low_window_the_chat_keeps_its_room(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("field-low");
    let (ws, cx) = open(cx, true);
    cx.simulate_resize(size(px(1400.), px(400.)));
    write(&ws, 12, cx);
    keys(&ws, true, cx);
    cx.run_until_parked();
    let panel = f32::from(cx.debug_bounds("agent-panel").unwrap().size.height);
    let h = tall(cx);
    assert!(h <= panel * SHARE && h > panel * SHARE - LINE, "{h} of {panel}");
    // Emptied: one line there too.
    write(&ws, 0, cx);
    assert_eq!(tall(cx), 76.);
}

/// It glides, and the chat's end goes with it in every frame.
#[gpui::test]
fn it_glides_and_the_chats_end_stays_in_view(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("field-glide");
    let (ws, cx) = open(cx, false);
    if motion::system_reduced() {
        return;
    }
    long_chat(&ws, cx);
    for (text, end) in [(7, 196.), (0, 76.)] {
        let on = text > 0;
        write(&ws, text, cx);
        let mut last = tall(cx);
        let mut between = 0;
        for _ in 0..5 {
            frame(40, cx);
            let now = tall(cx);
            assert!(if on { now >= last } else { now <= last }, "one way: {last} then {now}");
            between += usize::from(now != end && now != last);
            assert!(to_go(&ws, cx) <= 1., "still at the end at {now}: {}", to_go(&ws, cx));
            last = now;
        }
        assert!(between > 0, "through the heights between");
        assert_eq!(last, end);
    }
    // Scrolled up: what's read stays where it is.
    ws.update(cx, |ws, cx| {
        ws.move_chat(px(200.));
        cx.notify();
    });
    cx.run_until_parked();
    let at = ws.read_with(cx, |ws, _| ws.agent_scroll.offset());
    write(&ws, 5, cx);
    for _ in 0..5 {
        frame(40, cx);
        assert_eq!(ws.read_with(cx, |ws, _| ws.agent_scroll.offset()), at);
    }
    assert_eq!(tall(cx), 156.);
}

#[gpui::test]
fn after_send_it_is_one_line_again(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("field-send");
    let (ws, cx) = open(cx, true);
    keys(&ws, true, cx);
    write(&ws, 6, cx);
    assert_eq!(tall(cx), 176.);
    let (_tx, rx) = async_channel::unbounded::<RunEvent>();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "", "sent");
    assert_eq!(tall(cx), 76.);
}
