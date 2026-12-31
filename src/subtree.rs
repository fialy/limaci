//! The right-side subtree panel. Shows the open note, or the one its
//! header's pin holds it on (`Workspace::subtree_root`), as the root of a
//! rooted tree and virtualizes its descendants with `uniform_list` so a
//! deeply branched note scrolls smoothly.
//!
//! Its rows are the sidebar's (`sidebar::doc_row`, in `Slot::Subtree`):
//! the same size, ⋯ menu and rename, folded in this panel's own set
//! (`subtree_collapsed`). They drag as the sidebar's do (`tree_drag`), and
//! between the two panels; the header takes a drop into the root.

use crate::app::Workspace;
use crate::design::tooltip::Tipped;
use crate::design::{Pointer, color};
use crate::sidebar::Slot;
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::tree_drop::Row;
use learning_skills_core::{DocId, Library};
use std::collections::HashSet;

/// This panel's own look for its rows (the sidebar's height and indent
/// step, so a drag measures both alike): inset from the panel's sides,
/// padding before the chevron, the gap before the title, corners, text.
pub(crate) const ROW_X: f32 = 8.;
pub(crate) const ROW_PAD: f32 = 8.;
pub(crate) const TITLE_GAP: f32 = 4.;
pub(crate) const ROW_R: f32 = 6.;

impl Workspace {
    /// The note the right panel lists the notes under: the pinned one
    /// while it's in the library, else the open note.
    pub(crate) fn subtree_root(&self, cx: &App) -> Option<DocId> {
        self.pinned_root(cx).or(self.current)
    }

    fn pinned_root(&self, cx: &App) -> Option<DocId> {
        self.subtree_pin.filter(|&id| self.lib(cx).get(id).is_some())
    }

    /// Where the arrow over the list goes: the open note's parent. None at
    /// the top level, and when the open note isn't the listed one or under
    /// it (the panel is pinned on another).
    pub(crate) fn subtree_up(&self, cx: &App) -> Option<DocId> {
        let (lib, root, open) = (self.lib(cx), self.subtree_root(cx)?, self.current?);
        let mut at = Some(open);
        while at.is_some_and(|id| id != root) {
            at = at.and_then(|id| lib.parent(id));
        }
        at.and(lib.parent(open)).filter(|&id| lib.contains(id))
    }

    /// Where Return on the line over the list goes: up, as its arrow does,
    /// else to the listed note. None: that one is open.
    pub(crate) fn subtree_back(&self, cx: &App) -> Option<DocId> {
        self.subtree_up(cx).or_else(|| self.subtree_root(cx).filter(|&id| self.current != Some(id)))
    }

    /// Back to `to` by the line over the list: the pin goes off with it
    /// (the owner, 2026-12-30), so the panel follows the open note again.
    pub(crate) fn go_back_to(&mut self, to: DocId, window: &mut Window, cx: &mut Context<Self>) {
        if self.subtree_pin.take().is_some() {
            self.subtree_highlight = None;
        }
        self.open(to, window, cx);
        self.save_session(cx);
        cx.notify();
    }

    /// The header's pin: the panel stays on the note it lists while others
    /// open; again, and it follows the open note. Kept with the window.
    pub(crate) fn toggle_subtree_pin(&mut self, cx: &mut Context<Self>) {
        self.subtree_pin = if self.pinned_root(cx).is_some() { None } else { self.current };
        // Its keys' row may not be in the list shown now.
        self.subtree_highlight = None;
        self.save_session(cx);
        cx.notify();
    }
}

pub fn render(ws: &Workspace, _window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
    let root = ws.subtree_root(cx);
    let listed = root.and_then(|id| ws.lib(cx).get(id).map(|d| (id, d.title.text.clone())));
    let (name, flat) = match listed {
        Some((id, title)) => {
            let stripped = learning_skills_core::format::markdown::strip_markdown(&title);
            // A new note: no name yet, and nothing over it.
            let new = stripped.is_empty() && ws.current == Some(id) && ws.subtree_up(cx).is_none();
            let name = (!new).then(|| if stripped.is_empty() { "Untitled".to_string() } else { stripped });
            (name, flat_descendants(ws.lib(cx), &ws.sh(cx).subtree_collapsed, id))
        }
        None => (None, Vec::new()),
    };
    let total = flat.len();
    // Only while the line has somewhere to go: never on an empty one.
    let line_keys = ws.subtree_highlight.is_some() && ws.subtree_highlight == root && ws.subtree_back(cx).is_some() && ws.panel_ring(crate::app::PanelKeys::Subtree);
    let flat = std::rc::Rc::new(flat);

    let panel = div()
        .id("subtree-panel")
        .debug_selector(|| "subtree-panel".into())
        // A click on a row (after the row's own), the header or below the
        // rows: the keys here, with no ring until a key is pressed.
        .on_click(cx.listener(|ws, _: &gpui::ClickEvent, window, cx| ws.clicked_in_panel(crate::app::PanelKeys::Subtree, window, cx)))
        .relative()
        .w_full()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .pt(px(20.))
        // With no children there's no row to ring: the ring goes on the +.
        // No note is open (the new tab page): nothing.
        .when_some(root, |d, root| {
            d.child(header(ws, name, root, line_keys, total == 0 && !line_keys && ws.panel_ring(crate::app::PanelKeys::Subtree), cx))
                .when(total == 0, |d| d.child(empty_state()))
        })
        .child(
            uniform_list(
                "subtree-rows",
                total,
                cx.processor(move |ws, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|i| {
                            let (id, depth, has_children) = flat[i];
                            crate::sidebar::row_slot_in(crate::sidebar::doc_row(ws, id, Slot::Subtree, depth, has_children, cx), ROW_X)
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&ws.subtree_list_scroll)
            .flex_1(),
        )
        .child(crate::design::scroll::bar("subtree-bar", ws.subtree_list_scroll.clone()))
        .child(crate::tree_drag::measure(&ws.drop_zones.subtree));
    crate::tree_drag::track(panel, cx)
}

/// The rows under `root`, in tree order with their depth (its children at
/// 0) and whether they have children. The children of a folded row (this
/// panel's own fold state) are left out.
pub(crate) fn flat_descendants(lib: &Library, folded: &HashSet<DocId>, root: DocId) -> Vec<Row> {
    let mut out = Vec::new();
    for &child in lib.children(root) {
        push(lib, folded, child, 0, &mut out);
    }
    out
}

fn push(lib: &Library, folded: &HashSet<DocId>, id: DocId, depth: usize, out: &mut Vec<Row>) {
    let children = lib.children(id);
    out.push((id, depth, !children.is_empty()));
    if folded.contains(&id) {
        return;
    }
    for &child in children {
        push(lib, folded, child, depth + 1, out);
    }
}

/// The arrow's box; with the name's own padding, the name starts where the
/// rows' titles do.
const ARROW_W: f32 = 22.;
const NAME_PAD: f32 = ROW_PAD + crate::sidebar::CHEVRON_BOX + TITLE_GAP - ARROW_W;

/// The listed note's name on top: grey while another note is open, and no
/// box either way (the owner, 2026-12-30).
fn name_color(open: bool) -> Hsla {
    if open { color::foreground() } else { color::muted_foreground() }
}

/// The one line over the list, always at the same place (the owner,
/// 2026-12-30): up to the open note's parent, the listed note's name, the
/// pin that keeps the panel on it, and "+" for a new child. With no way up
/// there's no arrow, and a new note has no `name`: their room stays, so
/// nothing moves when they come (the owner, 2026-12-30). A row dropped
/// here goes into the listed note, last: it's measured for `tree_drag`.
/// `keys`: the panel's keys are on it; `ring`: on its +.
fn header(ws: &Workspace, name: Option<String>, root: DocId, keys: bool, ring: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let pinned = ws.pinned_root(cx).is_some();
    let up = ws.subtree_up(cx).map(|id| {
        let name = ws.lib(cx).get(id).map(|d| learning_skills_core::format::markdown::strip_markdown(&d.title.text)).filter(|t| !t.is_empty());
        (id, format!("Up to {}", name.unwrap_or_else(|| "Untitled".into())))
    });
    let open = ws.current == Some(root);
    div()
        .debug_selector(|| "subtree-line".into())
        .relative()
        .flex_none()
        .flex()
        .h(px(30.))
        .items_center()
        .mx(px(ROW_X))
        .mb(px(8.))
        .child(div().flex_none().w(px(ARROW_W)).h_full().when_some(up, |d, (to, says)| {
            d.child(
                div()
                    .id("subtree-up")
                    .debug_selector(|| "subtree-up".into())
                    .role(gpui::Role::Button)
                    .aria_label(says.clone())
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(ROW_R))
                    .child(crate::design::icons::icon("chevron-left", 16., color::sidebar_text()))
                    .cursor_control()
                    .hover(|d| d.bg(color::accent_hover()))
                    .tip_wrapped(says)
                    .on_click(cx.listener(move |ws, _, window, cx| ws.go_back_to(to, window, cx))),
            )
        }))
        .child(match name {
            None => div().flex_1().into_any_element(),
            Some(name) => div()
                .id("subtree-name")
                .debug_selector(|| "subtree-name".into())
                .role(gpui::Role::Button)
                .aria_label(if open { format!("{name}, open") } else { name.clone() })
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .pl(px(NAME_PAD))
                .pr(px(6.))
                .mr(px(6.))
                .rounded(px(ROW_R))
                .text_size(px(crate::design::shape::ui_text()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(name_color(open))
                .tip_wrapped(name.clone())
                .when(!open, |d| {
                    d.cursor_control().hover(|d| d.bg(color::accent_hover())).on_click(cx.listener(move |ws, _, window, cx| ws.go_back_to(root, window, cx)))
                })
                .child(div().min_w_0().truncate().child(name))
                .into_any_element(),
        })
        .map(|d| {
            let tip = if pinned { "Unpin (Follow the Open Note)" } else { "Pin (Stay on This Note)" };
            d.child(
                crate::design::button::icon_toggle("subtree-pin", "pin", pinned)
                    .debug_selector(move || if pinned { "subtree-pin-on" } else { "subtree-pin-off" }.into())
                    .role(gpui::Role::Button)
                    .aria_label(tip)
                    .tip(tip, None)
                    .on_click(cx.listener(|ws, _, _, cx| {
                        // Not a click in the panel: the keys stay where they are.
                        cx.stop_propagation();
                        ws.toggle_subtree_pin(cx);
                    })),
            )
            .child(
                div()
                    .id("subtree-add-child")
                    .ml(px(6.))
                    .debug_selector(|| "subtree-add-child-box".into())
                    .relative()
                    .occlude()
                    .flex_shrink_0()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(crate::design::shape::radius_small()))
                    .text_size(px(14.))
                    .text_color(color::muted_foreground())
                    .cursor_control()
                    .hover(|d| d.bg(color::accent_hover()).text_color(color::foreground()))
                    .child("+")
                    .when(ring, |d| {
                        let at = ws.panel_key_row.clone();
                        d.child(
                            div()
                                .debug_selector(|| "panel-key-row".into())
                                .absolute()
                                .inset_0()
                                .rounded(px(crate::design::shape::radius_small()))
                                .border_2()
                                .border_color(color::ring())
                                .child(canvas(move |b, _, _| at.set(Some(b)), |_, _, _, _| {}).size_full()),
                        )
                    })
                    .on_click(cx.listener(move |ws, _, window, cx| {
                        ws.add_child_in_place(root, crate::sidebar::Slot::Subtree, window, cx);
                    })),
            )
        })
        .when(keys, |d| {
            let at = ws.panel_key_row.clone();
            d.child(
                div()
                    .debug_selector(|| "panel-key-row".into())
                    .absolute()
                    .inset_0()
                    .rounded(px(ROW_R))
                    .border_2()
                    .border_color(color::ring())
                    .child(canvas(move |b, _, _| at.set(Some(b)), |_, _, _, _| {}).size_full()),
            )
        })
        .child(crate::tree_drag::measure(&ws.drop_zones.subtree_header))
        .into_any_element()
}

/// "No children": quiet words, never ringed (the owner, on 1019); with
/// the keys here the ring is on the header's +.
fn empty_state() -> impl IntoElement {
    div()
        .debug_selector(|| "subtree-empty".into())
        .flex_none()
        .mx(px(ROW_X))
        .pl(px(16.0 - ROW_X))
        .py(px(4.))
        .text_size(px(crate::design::shape::ui_text()))
        .text_color(color::muted_foreground())
        .child("No children")
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings in `gpui::test`, which shadows `#[test]`.
    use super::flat_descendants;
    use learning_skills_core::Library;
    use std::collections::HashSet;

    /// The name on top has the text's colour only while its note is open.
    #[test]
    fn the_name_on_top_is_grey_while_another_note_is_open() {
        use crate::design::color;
        assert_eq!([super::name_color(true), super::name_color(false)], [color::foreground(), color::muted_foreground()]);
        assert_ne!(super::name_color(true), super::name_color(false));
    }

    #[test]
    fn folding_a_row_hides_its_descendants_and_unfolding_brings_them_back() {
        let mut lib = Library::new();
        let root = lib.add_for_tests("root", None);
        let a = lib.add_for_tests("a", Some(root));
        let a1 = lib.add_for_tests("a1", Some(a));
        let a1x = lib.add_for_tests("a1x", Some(a1));
        let b = lib.add_for_tests("b", Some(root));
        let mut folded = HashSet::new();
        let all = vec![(a, 0, true), (a1, 1, true), (a1x, 2, false), (b, 0, false)];
        assert_eq!(flat_descendants(&lib, &folded, root), all);

        // A folded row still says it has children (its chevron shows).
        folded.insert(a);
        assert_eq!(flat_descendants(&lib, &folded, root), vec![(a, 0, true), (b, 0, false)]);
        // A fold further down is remembered while its parent is folded.
        folded.insert(a1);
        assert_eq!(flat_descendants(&lib, &folded, root), vec![(a, 0, true), (b, 0, false)]);
        folded.remove(&a);
        assert_eq!(flat_descendants(&lib, &folded, root), vec![(a, 0, true), (a1, 1, true), (b, 0, false)]);
        folded.remove(&a1);
        assert_eq!(flat_descendants(&lib, &folded, root), all);
    }
}
