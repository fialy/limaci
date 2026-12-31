//! What a window shows when it's too narrow for everything that's open.
//! The note is never drawn under `EDITOR_MIN_W`, nor the AI panel under
//! `AGENT_MIN_W`: the sidebar goes first, then one panel stays beside the
//! note, then that panel has the window to itself. Notes side by side keep
//! `notes_least` before the sidebar and a second panel may stay. What the person chose
//! to have open (`sidebar.open`, `subtree.open`, the session's AI panel)
//! isn't touched, so a wider window is as it was.

use crate::agent_panel::{AGENT_MIN_W, EDITOR_MIN_W};
use crate::app::{HEADER_H, PanelKeys, SIDEBAR_MAX_W, SIDEBAR_MIN_W, Workspace};
use crate::design::shape::sheet_gap;
use crate::design::{color, shadow};
use crate::theme;
use crate::persistence;
use gpui::{prelude::*, *};

/// What's in front where not everything open fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Front {
    Note,
    Ai,
    List,
}

pub(crate) struct Narrow {
    /// The window's width, as last drawn.
    pub(crate) w: f32,
    front: Front,
    /// The sidebar is open over the note, by its button.
    over: bool,
    /// The sidebar just opened over the note: the keys go to it.
    keys: bool,
}

impl Narrow {
    pub(crate) fn new(w: f32) -> Self {
        Narrow { w, front: Front::Ai, over: false, keys: false }
    }
}

/// What the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fit {
    /// The sidebar, beside the note.
    pub(crate) sidebar: bool,
    pub(crate) ai: bool,
    pub(crate) list: bool,
    /// The panel that has the window to itself: the note isn't drawn.
    pub(crate) alone: Option<Front>,
    /// Everything open is shown.
    pub(crate) all: bool,
}

/// The room beside the note: what's free around its sheet.
fn gaps(sidebar: bool) -> f32 {
    if sidebar { sheet_gap() } else { 2. * sheet_gap() }
}

/// The AI's sheet at its narrowest, and the ground on its right.
fn ai_least() -> f32 {
    AGENT_MIN_W + sheet_gap()
}

/// What `columns` notes side by side need, with the lines between them,
/// for the sidebar or a second panel to stay.
fn notes_least(columns: usize) -> f32 {
    const COLUMN_MIN_W: f32 = 300.;
    if columns < 2 {
        return EDITOR_MIN_W;
    }
    COLUMN_MIN_W * columns as f32 + crate::app::panes::SPLIT_W * (columns - 1) as f32
}

/// What a window `w` wide shows: `side` and `list` are the open sidebar's
/// and list's widths, `ai` whether the AI panel is open, `columns` how many
/// notes are side by side.
pub(crate) fn fit(w: f32, side: Option<f32>, list: Option<f32>, ai: bool, columns: usize, front: Front) -> Fit {
    let ai_w = if ai { ai_least() } else { 0. };
    let note = gaps(side.is_some()) + notes_least(columns);
    if side.unwrap_or(0.) + note + list.unwrap_or(0.) + ai_w <= w {
        return Fit { sidebar: side.is_some(), ai, list: list.is_some(), alone: None, all: true };
    }
    let some = |shows_ai: bool, shows_list: bool, alone: Option<Front>| {
        let all = alone.is_none() && side.is_none() && shows_ai == ai && shows_list == list.is_some();
        Fit { sidebar: false, ai: shows_ai, list: shows_list, alone, all }
    };
    let note = gaps(false) + notes_least(columns);
    if note + list.unwrap_or(0.) + ai_w <= w {
        return some(ai, list.is_some(), None);
    }
    if !ai && list.is_none() {
        return some(false, false, None);
    }
    // One panel: the one in front, else the one that's open. However many
    // notes there are, it covers them only where one wouldn't fit.
    let note = gaps(false) + EDITOR_MIN_W;
    let one = match front {
        Front::List if list.is_some() => Front::List,
        _ if ai => Front::Ai,
        _ => Front::List,
    };
    let one_w = if one == Front::Ai { ai_w } else { list.unwrap_or(0.) };
    if note + one_w <= w {
        return some(one == Front::Ai, one == Front::List, None);
    }
    match front {
        Front::Note => some(false, false, None),
        _ => some(one == Front::Ai, one == Front::List, Some(one)),
    }
}

impl Workspace {
    fn side_pref_w(&self) -> f32 {
        self.sidebar_width.round().clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
    }

    /// Whole points, as every panel's: a drag's fraction would put the
    /// title row's lines a pixel beside the panel's below.
    fn list_pref_w(&self) -> f32 {
        self.right_width.round().clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
    }

    fn fit_with(&self, sidebar: bool) -> Fit {
        let list = self.subtree_open.then(|| self.list_pref_w());
        fit(self.narrow.w, sidebar.then(|| self.side_pref_w()), list, self.agent_open, self.panes.count(), self.narrow.front)
    }

    /// What this window shows of what's open.
    pub(crate) fn fit(&self) -> Fit {
        self.fit_with(self.sidebar_open)
    }

    /// The sidebar is open over the note.
    pub(crate) fn sidebar_over(&self) -> bool {
        self.narrow.over && !self.fit_with(true).sidebar
    }

    /// The sidebar is on screen, beside the note or over it.
    pub(crate) fn sidebar_shown(&self) -> bool {
        self.fit().sidebar || self.sidebar_over()
    }

    /// The sidebar's width as drawn: over the note, some of it stays in
    /// sight.
    pub(crate) fn sidebar_w(&self) -> f32 {
        let w = self.side_pref_w();
        if self.sidebar_over() { w.min(self.narrow.w - 48.) } else { w }
    }

    /// The right list's width as drawn.
    pub fn right_w(&self) -> f32 {
        if self.fit().alone == Some(Front::List) { self.narrow.w } else { self.list_pref_w() }
    }

    /// What the notes keep while a panel's edge is dragged, as `fit` says:
    /// less, and the sidebar or the other panel would go.
    fn notes_keep(&self, f: Fit) -> f32 {
        if f.sidebar || f.ai && f.list { notes_least(self.panes.count()) } else { EDITOR_MIN_W }
    }

    /// The most the AI panel may be wide: `None`, it has the window.
    pub(crate) fn agent_room(&self) -> Option<f32> {
        let f = self.fit();
        if f.alone == Some(Front::Ai) {
            return None;
        }
        let side = if f.sidebar { self.side_pref_w() } else { 0. };
        let list = if f.list { self.list_pref_w() } else { 0. };
        Some(self.narrow.w - side - gaps(f.sidebar) - sheet_gap() - list - self.notes_keep(f))
    }

    /// The widest a side panel's edge may be dragged: what's beside it
    /// stays.
    pub(crate) fn side_room(&self, side: crate::divider::Side) -> f32 {
        let f = self.fit();
        let other = match side {
            crate::divider::Side::Left if self.sidebar_over() => return SIDEBAR_MAX_W,
            crate::divider::Side::Left => if f.list { self.list_pref_w() } else { 0. },
            crate::divider::Side::Right => if f.sidebar { self.side_pref_w() } else { 0. },
        };
        let ai = if f.ai { ai_least() } else { 0. };
        (self.narrow.w - other - ai - gaps(f.sidebar) - self.notes_keep(f)).floor().clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
    }

    /// The sidebar on screen: beside the note, and kept so, or over it
    /// where it doesn't fit.
    pub(crate) fn show_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_shown() {
            return;
        }
        if self.fit_with(true).sidebar {
            self.sidebar_open = true;
            persistence::write_meta("sidebar.open", "1");
        } else {
            self.narrow.over = true;
            self.narrow.keys = true;
        }
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar_shown() {
            self.show_sidebar(cx);
        } else if !self.close_sidebar_over() {
            self.sidebar_open = false;
            persistence::write_meta("sidebar.open", "0");
        }
        self.refocus_editor(window, cx);
        cx.notify();
    }

    /// The sidebar over the note goes; false when it wasn't there.
    pub(crate) fn close_sidebar_over(&mut self) -> bool {
        let was = self.sidebar_over();
        self.narrow.over = false;
        self.narrow.keys = false;
        was
    }

    /// The note on screen, where a panel had the window or the sidebar was
    /// over it.
    pub(crate) fn note_to_front(&mut self) {
        self.close_sidebar_over();
        if self.fit().alone.is_some() {
            self.narrow.front = Front::Note;
        }
    }

    /// `front` before the others, from under the sidebar too.
    pub(crate) fn panel_to_front(&mut self, front: Front, cx: &mut Context<Self>) {
        self.close_sidebar_over();
        self.narrow.front = front;
        // A list that made way doesn't come back for its keys.
        if front != Front::List && self.panel_keys == Some(PanelKeys::Subtree) && !self.fit().list {
            self.panel_keys_gone(cx);
        }
    }

    /// The AI panel would take the note's place in this window.
    pub(crate) fn ai_would_cover_the_note(&self) -> bool {
        let list = self.subtree_open.then(|| self.list_pref_w());
        let side = self.sidebar_open.then(|| self.side_pref_w());
        self.fit().alone.is_none() && fit(self.narrow.w, side, list, true, self.panes.count(), Front::Ai).alone.is_some()
    }

    /// At the start of each frame, once the window's width is known: the
    /// keys are never in something that isn't on screen.
    pub(crate) fn settle_narrow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.narrow.w = f32::from(window.viewport_size().width);
        if self.fit_with(true).sidebar {
            self.narrow.over = false;
        }
        if std::mem::take(&mut self.narrow.keys) && self.sidebar_over() && self.panel_keys.is_none() {
            self.panel_keys = Some(PanelKeys::Sidebar);
            self.panel_keys_by_click = true;
            window.focus(&self.panel_focus, cx);
        }
        let now = self.fit();
        if now.all {
            if self.narrow.front == Front::Note {
                self.narrow.front = Front::Ai;
            }
            return;
        }
        if !now.ai {
            // Never a microphone that's on out of sight.
            self.stop_dictation(cx);
        }
        // A name being typed in a sidebar that went: kept, as on Return.
        let in_sidebar = self.renaming.is_some() && self.rename_slot.is_some_and(|s| s != crate::sidebar::Slot::Subtree)
            || self.chat_renaming.is_some() && !self.ai_header.renaming_here;
        let title = self.renaming.is_some() && self.rename_slot.is_none();
        if in_sidebar && !self.sidebar_shown() || title && now.alone.is_some() {
            self.commit_rename(window, cx);
        }
        // The same in a list or an AI panel that went.
        if self.renaming.is_some() && self.rename_slot == Some(crate::sidebar::Slot::Subtree) && !now.list || self.chat_renaming.is_some() && self.ai_header.renaming_here && !now.ai {
            self.commit_rename(window, cx);
        }
        let field = self.agent_open && self.agent_field.focus_handle(cx).is_focused(window);
        let panel = self.panel_with_keys(window);
        if field && !now.ai {
            self.narrow.front = Front::Ai;
        } else if panel == Some(PanelKeys::Subtree) && self.subtree_open && !now.list {
            self.narrow.front = Front::List;
        }
        let now = self.fit();
        let gone = match panel {
            Some(PanelKeys::Sidebar) => !self.sidebar_shown(),
            Some(PanelKeys::Subtree) => !now.list,
            Some(PanelKeys::Tabs) => now.alone.is_some(),
            None => false,
        };
        if gone {
            self.panel_keys_gone(cx);
        }
        // What brings the note back says so (`note_to_front`); keys that
        // only fall to it, as when Settings closes, go to what's shown.
        let note = gone || self.editor.read(cx).focus.contains_focused(window, cx);
        match now.alone.filter(|_| note) {
            Some(Front::Ai) => {
                let field = self.agent_field.focus_handle(cx);
                window.focus(&field, cx);
            }
            Some(_) => {
                self.panel_keys = Some(PanelKeys::Subtree);
                self.panel_keys_by_click = true;
                window.focus(&self.panel_focus, cx);
            }
            None if gone => self.refocus_editor(window, cx),
            None => {}
        }
    }

    fn pressed_beside(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.close_sidebar_over();
        self.keys_to_note(window, cx);
    }

    /// The sidebar over the note, as a menu is: a press beside it closes
    /// it and goes no further.
    pub(crate) fn sidebar_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.sidebar_over() {
            return None;
        }
        let body = crate::sidebar::render(self, window, cx).into_any_element();
        // The AI's sheet may reach up into the title row: also there.
        let up = (self.ai_top() < HEADER_H).then(|| (self.right_w() + crate::design::shape::sheet_gap(), self.agent_width_in(), HEADER_H - self.ai_top()));
        Some(
            div()
                .absolute()
                .top(px(HEADER_H))
                .left_0()
                .right_0()
                .bottom_0()
                .child(div().id("beside-sidebar").debug_selector(|| "beside-sidebar".into()).absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(Self::pressed_beside)))
                .children(up.map(|(right, w, h)| {
                    div().id("beside-sidebar-up").absolute().top(px(-h)).h(px(h)).right(px(right)).w(px(w)).occlude().on_mouse_down(MouseButton::Left, cx.listener(Self::pressed_beside))
                }))
                .child(
                    div()
                        .debug_selector(|| "sidebar-over".into())
                        .absolute()
                        .top_0()
                        .left_0()
                        .bottom_0()
                        .occlude()
                        .bg(theme::window_surface())
                        .text_color(color::foreground())
                        .shadow(shadow::popover())
                        .child(body)
                        .when(crate::flat::on(), |d| d.child(div().debug_selector(|| "flat-over".into()).absolute().top_0().bottom_0().right_0().w(px(1.)).bg(color::flat_line()))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "narrow_tests.rs"]
mod tests;
