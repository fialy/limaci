//! Every window kept and brought back (windows.md §3, step 5).

use super::*;
use crate::app::panes::Side;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;
use std::time::Duration;

fn init(cx: &mut TestAppContext) {
    reset_for_test();
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
}

fn launch(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

fn another(cx: &mut TestAppContext, note: DocId) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_window_in(Some(note), window, cx));
    cx.run_until_parked();
    (ws, cx)
}

/// Three notes drawn from the library: the open one and two more.
fn notes(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> [DocId; 3] {
    ws.read_with(cx, |ws, cx| {
        let lib = ws.lib(cx);
        let first = ws.current.unwrap();
        let mut more = lib.roots().iter().chain(lib.children(first)).copied().filter(|&d| d != first);
        [first, more.next().unwrap(), more.next().unwrap()]
    })
}

fn kept() -> Vec<WindowState> {
    let lib = crate::persistence::load().expect("the temporary library");
    crate::persistence::read_meta(window_list::KEY).map(|v| window_list::from_meta(&v, &lib)).unwrap_or_default()
}

fn workspaces(cx: &mut TestAppContext) -> Vec<Entity<Workspace>> {
    cx.update(|cx| cx.windows().into_iter().filter_map(|w| w.downcast::<Workspace>()).filter_map(|w| w.entity(cx).ok()).collect())
}

#[gpui::test]
fn every_window_comes_back_with_its_panes_and_tabs(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("windows-back");
    init(cx);
    let mut second = cx.clone();
    let (a, acx) = launch(cx);
    let [one, two, three] = notes(&a, acx);
    // A: `one` and `two` in tabs on the left, `three` split off on the right,
    // the left focused, the AI panel open. B: on `two`.
    a.update_in(acx, |ws, window, cx| {
        ws.open_in_new_tab(two, false, window, cx);
        ws.split_with(three, Side::Right, window, cx);
        ws.focus_pane(0, window, cx);
        ws.agent_open = true;
    });
    let (_b, _bcx) = another(&mut second, two);
    let me = a.entity_id();
    a.update(acx, |ws, cx| quitting(me, ws, cx));
    let back = kept();
    assert_eq!(back.len(), 2, "both windows kept");
    assert_eq!(back[0].layout.leaves(), vec![0, 1]);
    assert!(back[0].agent_open);

    // The next launch: a new window made the way the app makes its first.
    reset_for_test();
    let mut third = second.clone();
    let before = workspaces(&mut third).len();
    let (c, ccx) = launch(&mut second);
    ccx.run_until_parked();
    c.read_with(ccx, |ws, _| {
        assert_eq!(ws.panes.layout.leaves(), vec![0, 1], "A's split");
        assert_eq!(ws.panes.focused, 0);
        assert_eq!(ws.current, Some(two), "the left pane on its shown tab");
        assert_eq!(ws.tabs.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), vec![one, two]);
        assert_eq!(ws.panes.parked[&1].current, Some(three));
        assert!(ws.agent_open);
    });
    let all = workspaces(&mut third);
    assert_eq!(all.len(), before + 2, "C, and B's own window opened beside it");
    let b2 = all.last().unwrap().clone();
    third.run_until_parked();
    third.update(|cx| {
        let ws = b2.read(cx);
        assert_eq!(ws.current, Some(two), "B's note");
        assert_eq!(ws.panes.count(), 1);
        assert!(!ws.writes_session, "the older keys stay the first window's");
    });
}

#[gpui::test]
fn a_window_closed_leaves_the_list_and_the_last_stays(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("windows-closed");
    init(cx);
    let mut second = cx.clone();
    let (a, acx) = launch(cx);
    let [_, two, _] = notes(&a, acx);
    let (b, bcx) = another(&mut second, two);
    // A change in either window writes the list a second later.
    a.update(acx, |ws, cx| ws.save_session(cx));
    acx.executor().advance_clock(Duration::from_secs(2));
    acx.run_until_parked();
    assert_eq!(kept().len(), 2);
    // B closes: it leaves (held here, it wouldn't be let go).
    drop(b);
    bcx.update(|window, _| window.remove_window());
    bcx.run_until_parked();
    acx.executor().advance_clock(Duration::from_secs(2));
    acx.run_until_parked();
    let left = kept();
    assert_eq!(left.len(), 1, "only A");
    assert_ne!(left[0].panes[0].1.tabs[0].id, two, "and it's A");
    // A, the last, closes right after a new tab: it stays, as the app
    // quits with it, tab and all.
    let [_, _, three] = notes(&a, acx);
    a.update_in(acx, |ws, window, cx| ws.open_in_new_tab(three, false, window, cx));
    drop(a);
    acx.update(|window, _| window.remove_window());
    acx.run_until_parked();
    acx.executor().advance_clock(Duration::from_secs(2));
    acx.run_until_parked();
    let last = kept();
    assert_eq!(last.len(), 1, "the last window stays in the list");
    assert!(last[0].panes[0].1.tabs.iter().any(|t| t.id == three), "with the tab opened just before");
}

#[gpui::test]
fn without_a_list_the_one_window_opens_as_before(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("windows-none");
    init(cx);
    let (a, acx) = launch(cx);
    acx.run_until_parked();
    a.read_with(acx, |ws, _| {
        assert_eq!(ws.panes.count(), 1);
        assert!(ws.writes_session);
    });
    assert!(cx.update(|cx| cx.windows().len()) == 1, "no other window opened");
}

/// Every window's AI panel's width, the least first.
fn agent_widths(cx: &mut TestAppContext) -> Vec<f32> {
    let all = workspaces(cx);
    let mut widths: Vec<_> = cx.update(|cx| all.iter().map(|w| w.read(cx).agent_width).collect());
    widths.sort_by(f32::total_cmp);
    widths
}

/// Each window's own width comes back; under 400, as older versions had
/// it, or none saved: 400, whatever another window has. A new window takes
/// the width last dragged to.
#[gpui::test]
fn each_window_keeps_its_agent_width(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("windows-agent-width");
    init(cx);
    for (kept, want) in [([400., 500.], [400., 500.]), ([0., 640.], [400., 640.]), ([320., 450.], [400., 450.]), ([280., 320.], [400., 400.]), ([520., 399.], [400., 520.])] {
        crate::persistence::with_conn(|c| {
            c.execute("DELETE FROM meta WHERE key = ?", [window_list::KEY]).unwrap();
        });
        let mut other = cx.clone();
        let (a, acx) = launch(cx);
        let [_, second, _] = notes(&a, acx);
        let (b, bcx) = another(&mut other, second);
        a.update(acx, |ws, _| ws.agent_width = kept[0]);
        b.update(bcx, |ws, _| ws.agent_width = kept[1]);
        crate::persistence::write_meta("agent.width", &kept[1].to_string());
        let me = a.entity_id();
        a.update(acx, |ws, cx| quitting(me, ws, cx));
        close_all(cx);
        // The next launch.
        let mut again = cx.clone();
        let (c, ccx) = launch(&mut again);
        let note = c.read_with(ccx, |ws, _| ws.current.unwrap());
        assert_eq!(agent_widths(cx), want, "{kept:?}");
        let (d, dcx) = another(&mut again, note);
        assert_eq!(d.read_with(dcx, |ws, _| ws.agent_width), kept[1].max(400.), "a new window: the last one saved");
        close_all(cx);
    }
}

/// The app gone, its windows written as they are kept already.
fn close_all(cx: &mut TestAppContext) {
    QUITTING.set(true);
    cx.update(|cx| {
        for w in cx.windows() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    cx.run_until_parked();
    reset_for_test();
}

/// The one width kept for the app, from any version.
#[gpui::test]
fn a_saved_agent_width_is_400_to_640(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("windows-agent-saved");
    init(cx);
    for (saved, want) in [("0", 400.), ("280", 400.), ("320", 400.), ("399.5", 400.), ("400", 400.), ("400.5", 400.5), ("520", 520.), ("640", 640.), ("900", 640.), ("wide", 400.)] {
        crate::persistence::with_conn(|c| {
            c.execute("DELETE FROM meta WHERE key = ?", [window_list::KEY]).unwrap();
        });
        crate::persistence::write_meta("agent.width", saved);
        let mut one = cx.clone();
        let (ws, wcx) = launch(&mut one);
        assert_eq!(ws.read_with(wcx, |ws, _| ws.agent_width), want, "{saved}");
        close_all(cx);
    }
}
