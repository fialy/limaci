//! A long chat in a whole `Workspace`, on a temporary library.

use crate::agent_panel::Line;
use crate::app::Workspace;
use gpui::{Entity, Pixels, TestAppContext, VisualTestContext, px, size};

fn long_chat<'a>(cx: &'a mut TestAppContext, name: &str) -> (Entity<Workspace>, &'a mut VisualTestContext, impl Sized + use<>) {
    let dir = crate::persistence::held_test_dir(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1400.), px(900.)));
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        ws.chat.update(cx, |c, cx| {
            for i in 0..40 {
                c.agent_log.push(Line::User(format!("SYNC TEST {i}")));
                c.agent_log.push(Line::Assistant("SYNC TEST a line of an answer.\n\n".repeat(3 + i % 5)));
            }
            cx.notify();
        });
        cx.notify();
    });
    frames(cx);
    (ws, cx, dir)
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn place(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Pixels, Pixels) {
    ws.read_with(cx, |ws, _| (ws.agent_scroll.offset().y, ws.agent_scroll.max_offset().y))
}

/// The heights kept are the real ones, wherever the chat is scrolled: its
/// length never changes, and an answer in view is drawn in full.
#[gpui::test]
fn the_chat_is_as_long_as_it_was(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-length");
    let (_, long) = place(&ws, cx);
    assert!(long > px(4000.));
    for part in [0., 0.3, 0.6, 1.] {
        ws.update(cx, |ws, cx| {
            ws.agent_follow = false;
            ws.agent_scroll.set_offset(gpui::point(px(0.), -long * part));
            cx.notify();
        });
        frames(cx);
        assert_eq!(place(&ws, cx), (-long * part, long));
        let known = ws.read_with(cx, |ws, _| ws.reply_views.iter().filter(|(i, v)| *i % 2 == 1 && v.tall.get().is_some()).count());
        assert_eq!(known, 40, "each still fits its room");
    }
}

/// Another width or text size: every one is laid out again.
#[gpui::test]
fn another_width_lays_them_out_again(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-width");
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.agent_log[1] = Line::Assistant("SYNC TEST a long paragraph that wraps. ".repeat(30));
            cx.notify();
        });
        cx.notify();
    });
    frames(cx);
    let first = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.reply_views[&1].tall.get().unwrap().2);
    let narrow = first(cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_width(crate::agent_panel::AGENT_MAX_W, window, false);
        cx.notify();
    });
    frames(cx);
    assert!(first(cx) < narrow, "far above the view, and still as tall as it is now");
}

/// A changed answer far above has its new height at once.
#[gpui::test]
fn a_changed_answer_is_measured_again(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-changed");
    let (_, before) = place(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, cx| {
            c.agent_log[1] = Line::Assistant("SYNC TEST a line of an answer.\n\n".repeat(20));
            cx.notify();
        });
        cx.notify();
    });
    frames(cx);
    assert!(place(&ws, cx).1 > before + px(200.));
}

fn to(ws: &Entity<Workspace>, y: Pixels, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.agent_follow = false;
        ws.agent_scroll.set_offset(gpui::point(px(0.), y));
        cx.notify();
    });
    cx.run_until_parked();
}

/// Text selected in an answer that's then scrolled far away: \u{2318}C copies it.
#[gpui::test]
fn selected_text_far_away_is_copied(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-copy");
    to(&ws, px(0.), cx);
    frames(cx);
    let b = cx.debug_bounds("agent-reply-1").unwrap();
    let from = b.origin + gpui::point(px(2.), px(16.));
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_move(from + gpui::point(px(120.), px(0.)), gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_up(from + gpui::point(px(120.), px(0.)), gpui::MouseButton::Left, Default::default());
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.reply_views[&1].editor.read(cx).core.sel.is_some_and(|s| !s.is_collapsed())), "selected");
    let long = place(&ws, cx).1;
    to(&ws, -long, cx);
    frames(cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    cx.simulate_keystrokes("cmd-c");
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.starts_with("SYNC TEST") && copied.len() < 40, "{copied:?}");
}

/// Scrolled fast, a jump a frame, up and down: the length and the place
/// asked for hold in every single frame, and what's in view is drawn in
/// that frame.
#[gpui::test]
fn a_fast_scroll_never_jumps(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-fast");
    let long = place(&ws, cx).1;
    for k in (0..12).chain((0..12).rev()) {
        let y = -(long * (k as f32 / 11.)).floor();
        to(&ws, y, cx);
        assert_eq!(place(&ws, cx), (y, long));
        let room = cx.debug_bounds("agent-scroll").unwrap();
        for i in (1..80).step_by(2) {
            let b = cx.debug_bounds(Box::leak(format!("agent-reply-{i}").into_boxed_str())).unwrap();
            if b.intersects(&room) {
                let first = ws.read_with(cx, |ws, cx| {
                    let ed = ws.reply_views[&i].editor.read(cx);
                    ed.block_bounds(ed.core.doc.blocks[0].id).unwrap().top()
                });
                assert!((first - b.top()).abs() < px(12.), "answer {i} is drawn where it is");
            }
        }
    }
}

/// One with a picture is laid out wherever it is: it's as tall as the
/// picture turns out to be.
#[gpui::test]
fn one_with_a_picture_is_never_put_aside(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-picture");
    ws.update(cx, |ws, cx| {
        let blocks = learning_skills_core::format::markdown::from_markdown("SYNC TEST\n\n![a loaf](nothing-here.png)");
        assert!(blocks.iter().any(super::grows), "{blocks:?}");
        ws.reply_views[&1].editor.update(cx, |ed, cx| ed.set_blocks(blocks, cx));
    });
    frames(cx);
    ws.read_with(cx, |ws, cx| {
        let whole = |i: usize| super::far_reply(&ws.reply_views[&i], 1., false, cx).whole;
        assert_eq!((whole(1), whole(3)), (true, false));
    });
}

/// A right-click's menu stays open while its message goes far away, and
/// nothing is drawn over and over: an answer's, and your own message's.
#[gpui::test]
fn an_open_menu_keeps_its_message(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = long_chat(cx, "far-menu");
    let long = place(&ws, cx).1;
    for (i, name) in [(1usize, "agent-reply-1"), (0, "agent-message-0")] {
        to(&ws, px(0.), cx);
        frames(cx);
        let at = cx.debug_bounds(name).unwrap().origin + gpui::point(px(6.), px(16.));
        cx.simulate_mouse_down(at, gpui::MouseButton::Right, Default::default());
        cx.simulate_mouse_up(at, gpui::MouseButton::Right, Default::default());
        cx.run_until_parked();
        let open = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.reply_views[&i].editor.read(cx).in_use());
        assert!(open(cx), "{name}: a menu");
        let keys = cx.update(|window, cx| window.focused(cx));
        to(&ws, -long, cx);
        for _ in 0..4 {
            frames(cx);
            assert!(open(cx), "{name}: still open");
            assert!(cx.update(|window, cx| window.focused(cx)) == keys, "{name}: the keys stay in it");
        }
        ws.update(cx, |ws, cx| ws.reply_views[&i].editor.clone().update(cx, |ed, cx| ed.close_context_menu(cx)));
        cx.run_until_parked();
    }
}
