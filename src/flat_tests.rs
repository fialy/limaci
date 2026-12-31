// Not `super::*`: that brings in `gpui::test`, which shadows `#[test]`.
use crate::app::{HEADER_H, Workspace};
use crate::persistence;
use crate::settings::{LAYOUT_KEY, Layout, layout_from_meta};
use crate::settings_overlay::SettingsHost;
use gpui::{TestAppContext, VisualTestContext, px, size};

fn at(cx: &mut VisualTestContext, id: &'static str) -> [f32; 4] {
    let b = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't drawn"));
    [f32::from(b.left()), f32::from(b.top()), f32::from(b.right()), f32::from(b.bottom())]
}

fn open(cx: &mut TestAppContext, w: f32, layout: Layout) -> (gpui::Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(w), px(720.)));
    ws.update_in(cx, |ws, window, cx| {
        let c = crate::settings::Change::Layout(layout);
        ws.write_setting(&c).unwrap();
        ws.apply_setting(&c, window, cx);
    });
    settle(cx);
    (ws, cx)
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

#[test]
fn only_the_word_flat_is_flat() {
    assert_eq!([None, Some(""), Some("floating"), Some("later")].map(layout_from_meta), [Layout::Floating; 4]);
    assert_eq!(layout_from_meta(Some("flat")), Layout::Flat);
}

/// Note, AI panel and list side by side with no gap, a line between each
/// two, the tab 20 from the sidebar's, and the AI's header over its panel.
#[gpui::test]
fn flat_has_no_gaps_and_a_line_between_the_panels(cx: &mut TestAppContext) {
    let _dir = persistence::TestDir::new("flat-lines");
    let (ws, cx) = open(cx, 1280., Layout::Flat);
    assert_eq!(persistence::read_meta(LAYOUT_KEY).as_deref(), Some("flat"));
    ws.update_in(cx, |ws, _, cx| {
        ws.agent_open = true;
        ws.subtree_open = true;
        cx.notify();
    });
    settle(cx);
    let (note, ai, list) = (at(cx, "note-sheet"), at(cx, "agent-panel"), at(cx, "right-column"));
    assert_eq!((note[1], note[2], note[3]), (HEADER_H, ai[0], 720.), "the note, up to the AI panel and the window's bottom");
    assert_eq!((ai[1], ai[2], list[2]), (HEADER_H, list[0], 1280.));
    let line = |cx: &mut VisualTestContext, id| at(cx, id);
    assert_eq!(line(cx, "flat-sidebar"), [note[0] - 1., 0., note[0], 720.]);
    assert_eq!(line(cx, "flat-ai"), [ai[0], HEADER_H, ai[0] + 1., 720.]);
    assert_eq!(line(cx, "flat-list"), [list[0], 0., list[0] + 1., 720.]);
    assert_eq!(line(cx, "flat-title"), [note[0], HEADER_H - 1., list[0], HEADER_H]);
    let tab = at(cx, "tab-open");
    assert_eq!((tab[0], tab[1], tab[3]), (note[0] + 20., 9., 39.));
    let head = at(cx, "ai-header");
    assert_eq!((head[0], head[1], head[3]), (ai[0], 0., HEADER_H));
    assert!(head[2] <= list[0]);
    // The list closed: the header ends before the window's four buttons.
    ws.update_in(cx, |ws, _, cx| {
        ws.subtree_open = false;
        cx.notify();
    });
    settle(cx);
    assert!(at(cx, "ai-header")[2] <= at(cx, "toggle-phone")[0]);
    assert_eq!(at(cx, "ai-header")[0], at(cx, "agent-panel")[0]);
}

/// The dividers are on the lines.
#[gpui::test]
fn a_divider_is_exactly_on_its_line(cx: &mut TestAppContext) {
    let _dir = persistence::TestDir::new("flat-dividers");
    let (ws, cx) = open(cx, 1280., Layout::Flat);
    ws.update_in(cx, |ws, _, cx| {
        ws.agent_open = true;
        ws.subtree_open = true;
        cx.notify();
    });
    for (id, lit, line) in [("sidebar-resize", "sidebar-resize-lit", "flat-sidebar"), ("agent-resize", "agent-resize-lit", "flat-ai"), ("right-resize", "right-resize-lit", "flat-list")] {
        ws.update_in(cx, |ws, _, cx| {
            ws.divider_hover = Some(id);
            cx.notify();
        });
        settle(cx);
        assert_eq!(at(cx, lit), at(cx, line), "{id}");
    }
}

/// The sidebar closed: the tab is 132 from the window's left edge.
#[gpui::test]
fn with_the_sidebar_closed_the_tab_is_after_the_button(cx: &mut TestAppContext) {
    let _dir = persistence::TestDir::new("flat-closed");
    let (ws, cx) = open(cx, 1280., Layout::Flat);
    ws.update_in(cx, |ws, _, cx| {
        ws.sidebar_open = false;
        cx.notify();
    });
    settle(cx);
    assert_eq!(at(cx, "tab-open")[0], 132.);
    assert_eq!((at(cx, "note-sheet")[0], at(cx, "flat-title")[0]), (0., 0.));
    assert!(cx.debug_bounds("flat-sidebar").is_none());
}

/// Back to Floating at once: the gaps, and none of the lines.
#[gpui::test]
fn floating_has_its_gaps_and_no_lines(cx: &mut TestAppContext) {
    let _dir = persistence::TestDir::new("flat-back");
    let (ws, cx) = open(cx, 1280., Layout::Flat);
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        let c = crate::settings::Change::Layout(Layout::Floating);
        ws.write_setting(&c).unwrap();
        ws.apply_setting(&c, window, cx);
    });
    settle(cx);
    let (note, ai) = (at(cx, "note-sheet"), at(cx, "agent-panel"));
    assert_eq!((ai[0] - note[2], note[3]), (8., 712.));
    assert_eq!(at(cx, "tab-open")[0], note[0] + 8.);
    assert!(at(cx, "ai-header")[1] >= HEADER_H);
    for id in ["flat-sidebar", "flat-ai", "flat-list", "flat-title"] {
        assert!(cx.debug_bounds(id).is_none(), "{id}");
    }
}

/// A long name is cut in its place: the header stays over its panel.
#[gpui::test]
fn a_long_chat_name_stays_over_the_ai_panel(cx: &mut TestAppContext) {
    let _dir = persistence::TestDir::new("flat-long");
    let long = "How much water goes into bread with 750 grams of flour, exactly";
    let id = persistence::save_chat(None, long, &[crate::agent_panel::Line::User("How much?".into())]).unwrap();
    let (ws, cx) = open(cx, 1280., Layout::Flat);
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        ws.pick_chat(id, window, cx);
    });
    for list in [true, false] {
        ws.update_in(cx, |ws, _, cx| {
            ws.subtree_open = list;
            cx.notify();
        });
        settle(cx);
        let (head, ai) = (at(cx, "ai-header"), at(cx, "agent-panel"));
        assert_eq!(head[0], ai[0], "list open: {list}");
        assert!(head[2] <= ai[2] && at(cx, "toggle-subtree")[2] <= 1280.);
        let name = at(cx, "ai-chat-title");
        assert!(name[0] >= at(cx, "ai-history")[2] && name[2] <= at(cx, "ai-new-chat")[0]);
    }
}

/// The list alone in a small window: the buttons stay in it.
#[gpui::test]
fn the_list_alone_leaves_the_buttons_on_screen(cx: &mut TestAppContext) {
    let _dir = persistence::TestDir::new("flat-alone");
    let (ws, cx) = open(cx, 520., Layout::Flat);
    ws.update_in(cx, |ws, _, cx| {
        ws.agent_open = false;
        ws.subtree_open = true;
        ws.panel_to_front(crate::narrow::Front::List, cx);
        cx.notify();
    });
    settle(cx);
    assert_eq!(at(cx, "right-column"), [0., HEADER_H, 520., 720.]);
    assert!(at(cx, "toggle-subtree")[2] <= 520.);
}
