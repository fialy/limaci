//! The new tab page (+ in the tab row, ⌘T): an empty title, and in the
//! middle "Search all notes" and the notes opened last. There's no note
//! until something is typed in the title or the text: its tab is on
//! `tabs::NEW_TAB` and `Workspace::current` is `None`, as when no note is
//! open. The first character makes the note (`note_from_new_tab`) under
//! the field or the editor it was typed in, which stay as they are, so the
//! caret, a composition (an accent) and undo go on.
//!
//! The list shows while the title and the text are empty; Return in the
//! empty title, or a click beside the list, leaves it for the text. The
//! keys stay in the title while a row is picked, so a letter is typed
//! there at once.

use super::{Workspace, panes};
use crate::design::{Pointer, color, icon};
use crate::list_keys::{CloseCard, RowDown, RowUp, Step, TakeRow};
use crate::persistence;
use crate::tabs::NEW_TAB;
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::{Block, BlockKind, DocId, Document};

/// The card's width, less in a narrow pane, and its padding.
const BLOCK_W: f32 = 460.;
const CARD_PAD: f32 = 8.;
const ROW_H: f32 = 32.;
const ROW_R: f32 = 8.;
/// How many of the notes opened last are listed.
const RECENT: usize = 6;

/// The title's key context while the list shows; with a row picked, and
/// with Vim keys on besides.
const PAGE: &str = "NewTabPage";
const PICKED: &str = "NewTabPicked";
const PICKED_VIM: &str = "NewTabPickedVim";
const IN_PAGE: &str = "NewTabPage > TextField";
const IN_PICKED: &str = "NewTabPicked > TextField";
const IN_PICKED_VIM: &str = "NewTabPickedVim > TextField";

/// The page's keys for Settings › Shortcuts, as bound below. A test
/// checks each one.
pub(crate) const SHOWN_KEYS: &[crate::shortcuts::Shown] = {
    use crate::shortcuts::{Group, Shown};
    &[
        Shown { group: Group::Tabs, name: "New tab page: a row down", keys: &["down"], action: "list_keys::RowDown", context: Some(IN_PAGE) },
        Shown { group: Group::Tabs, name: "New tab page: a row up, then the title", keys: &["up"], action: "list_keys::RowUp", context: Some(IN_PAGE) },
        Shown { group: Group::Tabs, name: "New tab page: open the picked row", keys: &["enter"], action: "list_keys::TakeRow", context: Some(IN_PICKED) },
        Shown { group: Group::Tabs, name: "New tab page: back to the title", keys: &["escape"], action: "list_keys::CloseCard", context: Some(IN_PICKED) },
        Shown { group: Group::Tabs, name: "New tab page: a row down (Vim keys, a row picked)", keys: &["j"], action: "list_keys::RowDown", context: Some(IN_PICKED_VIM) },
        Shown { group: Group::Tabs, name: "New tab page: a row up (Vim keys, a row picked)", keys: &["k"], action: "list_keys::RowUp", context: Some(IN_PICKED_VIM) },
    ]
};

/// After `text_field::init`: these win over the field's own ↑ ↓ (bound
/// later, at the same depth).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", RowDown, Some(IN_PAGE)),
        KeyBinding::new("up", RowUp, Some(IN_PAGE)),
        KeyBinding::new("enter", TakeRow, Some(IN_PICKED)),
        KeyBinding::new("escape", CloseCard, Some(IN_PICKED)),
        KeyBinding::new("j", RowDown, Some(IN_PICKED_VIM)),
        KeyBinding::new("k", RowUp, Some(IN_PICKED_VIM)),
    ]);
}

/// A pane's new tab page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewTab {
    /// The pane shows the page, with no note made yet.
    pub open: bool,
    /// The note made from the page, while the pane still shows it.
    pub made: Option<DocId>,
    /// That note's title is being typed for the first time: it's saved as
    /// it's typed, as the text is.
    naming: bool,
    /// The title as last saved while it's typed: another one in the
    /// library came from elsewhere (a sync round, the AI).
    saved: String,
    /// The keys were put in this page's title, and are in it still.
    in_title: bool,
    /// The caret went to the text of the empty page: no list.
    writing: bool,
    /// The row picked with the keys: 0 is the search, then the notes.
    pub(crate) row: Option<usize>,
    /// Whether the list shows, and Vim keys are on, as the pane was last
    /// drawn: the title is drawn inside the editor, which can't be read
    /// then.
    drawn: std::cell::Cell<(bool, bool)>,
}

impl NewTab {
    /// Note `id`, made from the page, is being named for the first time.
    pub(super) fn first_name_of(&self, id: DocId) -> bool {
        self.naming && self.made == Some(id)
    }

    pub fn page() -> Self {
        Self { open: true, ..Self::default() }
    }

    /// Another group has the keys.
    pub(super) fn keys_gone(&mut self) {
        self.in_title = false;
    }
}

/// Nothing was written: only empty paragraphs.
fn no_text(blocks: &[Block]) -> bool {
    blocks.iter().all(|b| matches!(b.kind, BlockKind::Text) && b.text.text.is_empty() && b.children.is_empty())
}

impl Workspace {
    /// The pane shows the page and no note.
    pub(crate) fn on_new_tab(&self) -> bool {
        self.new_tab.open && self.current.is_none()
    }

    /// The page, or the note made from it, with nothing in its title and
    /// its text.
    fn new_tab_empty(&self, cx: &App) -> bool {
        let text = || no_text(&self.editor.read(cx).core.doc.blocks);
        if self.on_new_tab() {
            return text();
        }
        let Some(id) = self.current.filter(|&id| self.new_tab.made == Some(id)) else { return false };
        // Its title as it's typed, before that's kept.
        let title = if self.renaming == Some(id) && self.rename_slot.is_none() {
            self.rename_field.read(cx).text().is_empty()
        } else {
            self.lib(cx).get(id).is_some_and(|d| d.title.text.is_empty())
        };
        title && text()
    }

    /// The pane is a new tab to look at: the page, or its note with
    /// everything deleted again (and no note put under it meanwhile).
    pub(crate) fn shows_new_tab(&self, cx: &App) -> bool {
        self.on_new_tab() || (self.new_tab_empty(cx) && self.current.is_some_and(|id| self.lib(cx).children(id).is_empty()))
    }

    /// The title of this pane's tab `id`.
    pub(crate) fn tab_title(&self, id: DocId, cx: &App) -> String {
        let id = if self.current == Some(id) && self.shows_new_tab(cx) { NEW_TAB } else { id };
        crate::tabs::title(self.lib(cx), id)
    }

    /// The list shows.
    pub(crate) fn new_tab_listed(&self, cx: &App) -> bool {
        !self.new_tab.writing && self.new_tab_empty(cx)
    }

    /// The keys are for the page's title, with the list under it.
    pub(crate) fn naming_on_new_tab(&self, cx: &App) -> bool {
        let title = self.renaming.is_some_and(|r| r == NEW_TAB || Some(r) == self.new_tab.made);
        title && self.rename_slot.is_none() && self.chat_renaming.is_none() && self.new_tab_listed(cx)
    }

    /// The + in group `pane`'s tab row, and ⌘T: its new tab page, the empty one
    /// it has already if there is one.
    pub(crate) fn open_new_tab(&mut self, pane: panes::PaneId, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_pane(pane, window, cx);
        // A name being typed is kept before its note is left.
        if self.renaming.is_some_and(|r| r != NEW_TAB) || self.chat_renaming.is_some() {
            self.commit_rename(window, cx);
        }
        self.sync_tabs(cx);
        if self.new_tab_empty(cx) {
            self.note_to_front();
            self.new_tab.writing = false;
            match self.new_tab.made {
                Some(made) if self.over_the_note(cx).is_none() => self.start_rename(made, None, window, cx),
                _ => self.refocus_editor(window, cx),
            }
            cx.notify();
            return;
        }
        self.previous_tab = self.tabs.active_tab().map(|t| t.id);
        let i = self.tabs.open(NEW_TAB);
        self.tabs.activate(i);
        self.show_active_tab(window, cx);
    }

    /// The page in place of the note shown, which is left as when another
    /// is opened.
    pub(super) fn show_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.is_some_and(|r| self.lib(cx).contains(r)) {
            self.commit_rename(window, cx);
        }
        self.unpick(cx);
        self.leave_note(cx);
        self.put_new_tab(cx);
        self.sidebar_highlight = None;
        self.refocus_editor(window, cx);
        self.save_session(cx);
        cx.notify();
    }

    /// The pane on the page (the note it showed is gone or left).
    pub(super) fn put_new_tab(&mut self, cx: &mut Context<Self>) {
        self.show_doc(None, Document::default(), cx);
        self.current = None;
        self.nav_history.clear();
        self.nav_cursor = 0;
        self.new_tab = NewTab::page();
    }

    /// The keys in the page's empty title.
    pub(super) fn focus_new_tab_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Another name being typed is kept first; that ends here again.
        if self.renaming.is_some_and(|r| r != NEW_TAB) || self.chat_renaming.is_some() {
            return self.commit_rename(window, cx);
        }
        self.new_tab.writing = false;
        self.new_tab.row = None;
        self.new_tab.in_title = true;
        if self.renaming == Some(NEW_TAB) {
            let title = self.rename_field.focus_handle(cx);
            window.focus(&title, cx);
        } else {
            self.naming_new = None;
            self.renaming = Some(NEW_TAB);
            self.rename_slot = None;
            // ⌘Z here never brings back another note's name.
            self.rename_field.update(cx, |f, cx| f.forget(cx));
            self.begin_rename("", true, window, cx);
        }
        cx.notify();
    }

    /// Where the keys go on the page, when nothing is in front of it: its
    /// title, or its text once it was gone to. Whether it was the title.
    pub(super) fn keys_to_new_tab_title(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let title = self.on_new_tab() && !self.new_tab.writing;
        if title {
            self.focus_new_tab_title(window, cx);
        }
        title
    }

    /// The keys back at `was`, where they were before the AI ran a command
    /// that may have shown another note, or the page. Never in a title
    /// that isn't there any more, nor in the text of a group it closed
    /// (`text`: the editor there was): what's typed next would be lost.
    pub(crate) fn keys_back_after_ai(&mut self, was: Option<FocusHandle>, text: &Entity<crate::editor::Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let here = |e: &Entity<_>| e.entity_id() == text.entity_id();
        if was.as_ref() == Some(&text.read(cx).focus) && !here(&self.editor) && !self.panes.parked.values().any(|p| here(&p.editor)) {
            return;
        }
        let waits = self.renaming == Some(NEW_TAB);
        let in_field = was.as_ref() == Some(&self.rename_field.focus_handle(cx));
        // The AI opened the page over the text that had them: they stay in
        // its title.
        let from_text = was.as_ref() == Some(&self.editor.read(cx).focus);
        if waits && self.on_new_tab() && from_text {
            return;
        }
        if waits && (!self.on_new_tab() || !in_field) {
            self.renaming = None;
            self.new_tab.in_title = false;
        }
        match was {
            Some(_) if in_field && self.renaming.is_none() && self.chat_renaming.is_none() => self.refocus_editor(window, cx),
            Some(f) => window.focus(&f, cx),
            None => window.blur(cx),
        }
    }

    /// Return in the empty title, or a click beside the list: the caret in
    /// the text, the list gone.
    pub(crate) fn write_on_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A name being typed, here or in a list, is kept.
        if self.renaming.is_some_and(|r| r != NEW_TAB) || self.chat_renaming.is_some() {
            self.commit_rename(window, cx);
        }
        self.new_tab.writing = true;
        self.new_tab.row = None;
        self.new_tab.in_title = false;
        self.renaming = None;
        self.refocus_editor(window, cx);
        self.editor.update(cx, |ed, cx| ed.start_writing(window, cx));
        cx.notify();
    }

    /// Return in a note's title. A new note with no text yet: on to its
    /// text, to type at once.
    pub(super) fn title_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let new = self.rename_slot.is_none()
            && self.renaming.is_some_and(|id| self.current == Some(id) && self.sh(cx).made_here.contains(&id))
            && no_text(&self.editor.read(cx).core.doc.blocks);
        self.commit_rename(window, cx);
        if new {
            self.editor.update(cx, |ed, cx| ed.start_writing(window, cx));
        }
    }

    /// The title field changed: the page's first character makes the note;
    /// after that its title is saved as it's typed.
    pub(super) fn new_tab_title_typed(&mut self, cx: &mut Context<Self>) {
        if self.rename_slot.is_some() || self.chat_renaming.is_some() {
            return;
        }
        let text = self.rename_field.read(cx).text().to_string();
        match self.renaming {
            Some(NEW_TAB) if self.on_new_tab() && !text.is_empty() => {
                self.note_from_new_tab(&text, cx);
            }
            Some(id) if self.new_tab.naming && self.new_tab.made == Some(id) && self.current == Some(id) => {
                self.new_tab.row = None;
                self.new_tab.writing = false;
                self.editor.update(cx, |ed, cx| {
                    ed.core.rename(&text);
                    cx.notify();
                });
                self.new_tab.saved = text;
                self.flush_current(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// The title of the page's note, if it's being typed, is kept: before
    /// the caret goes on, or another note is shown.
    pub(super) fn keep_new_tab_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_tab.made.is_some() && self.renaming == self.new_tab.made && self.rename_slot.is_none() {
            self.commit_rename(window, cx);
        }
    }

    /// The page's note is being named for the first time.
    pub(super) fn new_tab_naming(&self) -> bool {
        self.new_tab.naming && self.new_tab.made.is_some() && self.renaming == self.new_tab.made && self.rename_slot.is_none()
    }

    /// Note `id`'s naming ended. Whether it was the page's note, named for
    /// the first time.
    pub(super) fn new_tab_named(&mut self, id: DocId) -> bool {
        let first = self.new_tab.first_name_of(id);
        self.new_tab.naming = false;
        self.new_tab.in_title = false;
        self.new_tab.row = None;
        first
    }

    /// The library changed: a title that a sync round or the AI gave the
    /// note while its first one is being typed goes into the field, so the
    /// next key doesn't write the old one over it.
    pub(super) fn new_tab_title_changed_elsewhere(&mut self, cx: &mut Context<Self>) {
        if !self.new_tab_naming() {
            return;
        }
        let Some(now) = self.new_tab.made.and_then(|id| self.lib(cx).get(id)).map(|d| d.title.text.clone()) else { return };
        if now != self.new_tab.saved {
            self.new_tab.saved = now.clone();
            self.rename_field.update(cx, |f, cx| f.set_text(&now, cx));
        }
    }

    /// Its title is typed in again: from empty, it's the first time still.
    pub(super) fn new_tab_renaming(&mut self, id: DocId, empty: bool) {
        if self.new_tab.made == Some(id) {
            self.new_tab.naming = empty;
            self.new_tab.saved.clear();
            self.new_tab.writing = false;
            self.new_tab.row = None;
        }
    }

    /// The pane's editor changed, before that's saved: the page's first
    /// character in the text makes the note.
    pub(super) fn new_tab_text_typed(&mut self, cx: &mut Context<Self>) {
        if self.on_new_tab() {
            if !no_text(&self.editor.read(cx).core.doc.blocks) {
                self.note_from_new_tab("", cx);
            }
            return;
        }
        if self.new_tab.writing && self.new_tab.made == self.current && !no_text(&self.editor.read(cx).core.doc.blocks) {
            self.new_tab.writing = false;
            cx.notify();
        }
    }

    /// The page's title waits for typing, or its note's first one is being
    /// typed: that's no rename in the way of a drag or of a panel's keys.
    pub(crate) fn new_tab_title_waits(&self) -> bool {
        self.renaming == Some(NEW_TAB) || self.new_tab_naming()
    }

    /// The notes the other windows show, in every group, are naming, or
    /// are storing pictures for, but for windows that are leaving too.
    pub(super) fn other_windows_show(&self, cx: &mut App) -> Vec<DocId> {
        let mut shown = Vec::new();
        if let Some(me) = self.me {
            crate::shared::for_other_windows(cx, me, |ws, _, _| {
                if !ws.left {
                    shown.extend(ws.current.into_iter().chain(ws.panes.parked.values().filter_map(|p| p.current)).chain(ws.renaming).chain(ws.picture_jobs.notes()));
                }
            });
        }
        shown
    }

    /// Quitting or closing the window: a group that hasn't the keys may
    /// still show a new note with nothing in it. It goes, as in the group
    /// that has them (unless another group or window shows it). So does one
    /// that was only kept for a picture, which isn't coming now.
    pub(super) fn drop_emptied_new_tabs(&mut self, cx: &mut App) {
        let mut shown: Vec<DocId> = self.current.into_iter().collect();
        shown.extend(self.other_windows_show(cx));
        let made: Vec<DocId> = self.panes.parked.values().filter(|p| no_text(&p.editor.read(cx).core.doc.blocks)).filter_map(|p| p.current).chain(self.picture_jobs.notes()).filter(|id| !shown.contains(id)).collect();
        self.take_given_titles(cx);
        let gone: Vec<DocId> = self.shared.update(cx, |sh, cx| {
            let gone: Vec<DocId> = made.into_iter().filter(|&id| super::drop_if_left_blank(&mut sh.library, &mut sh.made_here, id)).collect();
            if !gone.is_empty() {
                cx.notify();
                persistence::save_changes(&mut sh.library);
            }
            gone
        });
        for p in self.panes.parked.values_mut().filter(|p| p.current.is_some_and(|c| gone.contains(&c))) {
            p.current = None;
        }
    }

    /// Something other than typing goes into the page's text (a picture, a
    /// recording): its note first.
    pub(crate) fn note_for_new_tab(&mut self, cx: &mut Context<Self>) {
        if self.on_new_tab() {
            self.note_from_new_tab("", cx);
        }
    }

    /// The page's note, made now at the top level, with `title` and what's
    /// in the editor. The editor and the title's field aren't touched.
    fn note_from_new_tab(&mut self, title: &str, cx: &mut Context<Self>) -> DocId {
        let id = self.new_note(None, None, cx);
        let created = self.lib(cx).get(id).map_or(0, |d| d.created_at);
        self.editor.update(cx, |ed, cx| {
            ed.core.doc.created_at = created;
            if !title.is_empty() {
                ed.core.rename(title);
            }
            cx.notify();
        });
        self.current = Some(id);
        self.nav_history = vec![id];
        self.nav_cursor = 0;
        // The keys in the page's title stay there, on the note's now. (Of
        // another group's page, `renaming` isn't touched.)
        let naming = self.new_tab.in_title && self.renaming == Some(NEW_TAB);
        self.new_tab = NewTab { made: Some(id), naming, in_title: naming, saved: title.to_string(), ..NewTab::default() };
        if naming {
            self.renaming = Some(id);
        }
        super::tree_moves::seen(self.lib(cx), id);
        crate::kept_undo::back(&self.shared, &self.editor, Some(id), cx);
        // None of it is in the library yet: this takes it all.
        self.synced_rev = u64::MAX;
        self.save_current(cx);
        self.persist_structure(cx);
        crate::ai_lock_ui::after_create(None, id);
        self.search.recent.push(id);
        persistence::write_meta(crate::search_overlay::RECENT_KEY, &self.search.recent.to_meta());
        self.sidebar_highlight = Some(id);
        self.save_session(cx);
        cx.notify();
        id
    }

    /// The notes listed: those opened last that no tab of this window has.
    pub(crate) fn new_tab_notes(&self, cx: &App) -> Vec<DocId> {
        let lib = self.lib(cx);
        let open = |id: DocId| self.current == Some(id) || self.tabs.index_of(id).is_some() || self.panes.parked.values().any(|p| p.current == Some(id) || p.tabs.index_of(id).is_some());
        self.search.recent.iter().filter(|&id| lib.contains(id) && !open(id)).take(RECENT).collect()
    }

    /// ↓ from the title into the list, ↑ back up to it.
    fn new_tab_step(&mut self, to: Step, cx: &mut Context<Self>) {
        let last = self.new_tab_notes(cx).len();
        self.new_tab.row = match (to, self.new_tab.row) {
            (Step::Up, None | Some(0)) => None,
            (Step::Up, Some(i)) => Some(i.min(last + 1) - 1),
            (_, None) => Some(0),
            (_, Some(i)) => Some((i + 1).min(last)),
        };
        cx.notify();
    }

    /// Row `i`: the search, or a note, in this tab.
    fn take_new_tab_row(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i == 0 {
            self.search.set_titles_only(false, cx);
            return self.open_search(window, cx);
        }
        if let Some(&id) = self.new_tab_notes(cx).get(i - 1) {
            self.open(id, window, cx);
        }
    }
}

/// The page's title, `field` while the keys are in it: the keys of the
/// list are the title's.
pub(super) fn title_keys(ws: &Workspace, field: Div, cx: &mut Context<Workspace>) -> Div {
    let (listed, vim) = ws.new_tab.drawn.get();
    if !listed {
        return field;
    }
    let mut context = PAGE.to_string();
    if ws.new_tab.row.is_some() {
        context = format!("{context} {PICKED}");
        if vim {
            context = format!("{context} {PICKED_VIM}");
        }
    }
    field
        .key_context(context.as_str())
        .on_action(cx.listener(|ws, _: &RowDown, _, cx| ws.new_tab_step(Step::Down, cx)))
        .on_action(cx.listener(|ws, _: &RowUp, _, cx| ws.new_tab_step(Step::Up, cx)))
        .on_action(cx.listener(|ws, _: &TakeRow, window, cx| {
            if let Some(i) = ws.new_tab.row {
                ws.take_new_tab_row(i, window, cx);
            }
        }))
        .on_action(cx.listener(|ws, _: &CloseCard, _, cx| {
            ws.new_tab.row = None;
            cx.notify();
        }))
}

/// The list, on a card as a menu's, over the note's area under the title:
/// centred across, a little above the middle; in a low window right under
/// the title.
pub(super) fn render(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let listed = ws.new_tab_listed(cx);
    ws.new_tab.drawn.set((listed, ws.editor.read(cx).vim.on));
    if !listed {
        return None;
    }
    let row = |i: usize, name: &'static str, icon_name: &'static str, text: String, right: Option<AnyElement>, cx: &mut Context<Workspace>| {
        let picked = ws.new_tab.row == Some(i);
        div()
            .id((name, i))
            .debug_selector(move || if picked { "new-tab-picked".into() } else { format!("new-tab-row-{i}") })
            .w_full()
            .h(px(ROW_H))
            .flex_none()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(ROW_R))
            .text_size(px(13.))
            .text_color(color::foreground())
            .cursor_control()
            .map(|d| if picked { d.bg(color::menu_selected()) } else { d.hover(|s| s.bg(color::accent())) })
            .child(icon(icon_name, 14., color::muted_foreground()))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
            .children(right)
            .on_click(cx.listener(move |ws, _, window, cx| ws.take_new_tab_row(i, window, cx)))
    };
    let small = |text: SharedString| div().flex_none().max_w(relative(0.4)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(12.)).text_color(color::muted_foreground()).child(text);
    let notes = ws.new_tab_notes(cx);
    let key = crate::shortcuts::key_of(&super::OpenSearch, cx).map(|k| small(k).into_any_element());
    let search = row(0, "new-tab-search", "search", "Search all notes".into(), key, cx);
    let rows: Vec<_> = notes
        .iter()
        .enumerate()
        .map(|(n, &id)| {
            let parent = ws.lib(cx).parent(id).map(|p| small(crate::tabs::title(ws.lib(cx), p).into()).into_any_element());
            row(n + 1, "new-tab-note", "file-text", crate::tabs::title(ws.lib(cx), id), parent, cx)
        })
        .collect();
    let block = crate::design::menu::ground(div())
        .p(px(CARD_PAD))
        .debug_selector(|| "new-tab-list".into())
        .flex_none()
        .w_full()
        .max_w(px(BLOCK_W))
        .flex()
        .flex_col()
        // The keys stay where they are, and a press between two rows isn't
        // one on the empty page.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(search)
        .when(!rows.is_empty(), |d| {
            d.child(div().debug_selector(|| "new-tab-line".into()).flex_none().h(px(1.)).mt(px(6.)).bg(color::border())).child(
                div()
                    .debug_selector(|| "new-tab-recent".into())
                    .flex_none()
                    .px(px(8.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .text_size(px(12.))
                    .text_color(color::muted_foreground())
                    .child("Recent"),
            )
        })
        .children(rows);
    Some(
        div()
            .id("new-tab-page")
            .debug_selector(|| "new-tab-page".into())
            .absolute()
            .top(px(super::TITLE_ROW_H))
            .bottom_0()
            .left_0()
            .right_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .px(px(16.))
            // Room for the card's edge and shadow in a low window.
            .pt(px(4.))
            .pb(px(16.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|ws, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    ws.write_on_new_tab(window, cx);
                }),
            )
            // What's left over: two parts above, three below.
            .child(div().flex_basis(px(0.)).flex_grow(2.))
            .child(block)
            .child(div().flex_basis(px(0.)).flex_grow(3.))
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "new_tab_tests.rs"]
mod tests;
