//! Several notes picked in one list (the sidebar's tree, Pinned, or the
//! right panel) and what's done to them together. ⇧-click picks every row
//! from the last one to there; while rows are picked, ⌘-click adds or
//! takes away one (with none picked it opens a tab in the background, as
//! always). A plain click, Escape or another note opening lets them go.
//!
//! A drag of a picked row takes them all, and a picked row's menu acts on
//! them all (`many_menu`). A note goes with the one it's under, so a move
//! or a delete is told only of the topmost picked ones (`tops`). Each of
//! those is one step: one save, one notice, one Undo.
//!
//! Only rows the list shows count: one hidden in a folded row is never
//! moved or deleted unseen (`drop_hidden_picks`). Notes are held by slug
//! too, as a sync can give a deleted note's id to a new one.

use crate::app::Workspace;
use crate::design::menu::{MenuItem, MenuSeparator, Popover};
use crate::move_undo::place_of;
use crate::sidebar::{RowKey, Slot, close_row_menu};
use gpui::{App, ClickEvent, Context, ParentElement, PromptLevel, Window};
use learning_skills_core::tree_drop::{DropAt, Landing, resolve};
use learning_skills_core::{DocId, Library};
use std::collections::{HashMap, HashSet};

/// The rows picked, in one list.
pub struct RowSel {
    slot: Slot,
    /// The note the right panel listed then: with another there, none of
    /// these are picked.
    root: Option<DocId>,
    /// Each with its slug.
    ids: HashMap<DocId, String>,
    /// Where a ⇧-click's range starts.
    anchor: DocId,
}

/// The last move of several notes, for its notice's Undo.
pub struct LastMoves {
    /// Each note, and what it was under.
    notes: Vec<(DocId, Option<DocId>)>,
    /// The old parents' lists as they were, for the notes' old places.
    lists: Vec<(Option<DocId>, Vec<DocId>)>,
    /// What they were put under: elsewhere now, one was moved since.
    to: Option<DocId>,
    cut: bool,
}

impl RowSel {
    fn has(&self, lib: &Library, id: DocId) -> bool {
        self.ids.get(&id).is_some_and(|slug| lib.slug(id) == Some(slug.as_str()))
    }
}

/// `ids` as they're held while something waits for an answer.
pub(crate) fn slugs_of(lib: &Library, ids: &[DocId]) -> Vec<String> {
    ids.iter().filter_map(|&id| lib.slug(id).map(str::to_string)).collect()
}

/// The same notes now; those gone since are left out.
pub(crate) fn from_slugs(lib: &Library, slugs: &[String]) -> Vec<DocId> {
    slugs.iter().filter_map(|s| lib.id_for_slug(s)).collect()
}

impl LastMoves {
    /// One of them has another id now (`made`: old to new).
    pub(crate) fn is_of(&self, made: &HashMap<DocId, DocId>) -> bool {
        self.notes.iter().any(|(id, _)| made.contains_key(id))
    }
}

fn siblings(lib: &Library, parent: Option<DocId>) -> &[DocId] {
    match parent {
        Some(p) => lib.children(p),
        None => lib.roots(),
    }
}

/// `ids` without those under another of them, in the same order.
pub(crate) fn tops(lib: &Library, ids: &[DocId]) -> Vec<DocId> {
    let all: HashSet<DocId> = ids.iter().copied().collect();
    let under_another = |id: DocId| {
        let mut up = lib.parent(id);
        while let Some(p) = up {
            if all.contains(&p) {
                return true;
            }
            up = lib.parent(p);
        }
        false
    };
    ids.iter().copied().filter(|&id| lib.contains(id) && !under_another(id)).collect()
}

/// Whether `ids` can all go to `at`: not into one of themselves. One note
/// alone must also go somewhere else than where it is.
pub(crate) fn can_drop(lib: &Library, ids: &[DocId], at: DropAt) -> bool {
    if let [id] = ids {
        return matches!(resolve(lib, *id, at), Landing::Move { .. });
    }
    let mut up = match at {
        DropAt::Before(t) | DropAt::After(t) | DropAt::Into(t) if !lib.contains(t) => return false,
        DropAt::Before(t) | DropAt::After(t) => lib.parent(t),
        DropAt::Into(t) => Some(t),
        DropAt::End => None,
    };
    while let Some(p) = up {
        if ids.contains(&p) {
            return false;
        }
        up = lib.parent(p);
    }
    !ids.is_empty() && ids.iter().all(|&id| lib.contains(id))
}

/// `ids` (none under another) put at `at`, side by side in their order.
/// `false`: they can't go there, or are there already.
fn place_all(lib: &mut Library, ids: &[DocId], at: DropAt) -> bool {
    if !can_drop(lib, ids, at) {
        return false;
    }
    let places = |lib: &Library| ids.iter().map(|&id| place_of(lib, id)).collect::<Vec<_>>();
    let before = places(lib);
    // Beside a row: named by the nearest note there that stays, as the row
    // itself may be one of those moving.
    let mut next = match at {
        DropAt::Before(t) | DropAt::After(t) => {
            let parent = lib.parent(t);
            let list = siblings(lib, parent);
            let gap = list.iter().position(|&s| s == t).unwrap_or(0) + usize::from(matches!(at, DropAt::After(_)));
            let stays = |s: &&DocId| !ids.contains(s);
            match (list[..gap].iter().rev().find(stays), list[gap..].iter().find(stays), parent) {
                (Some(&s), _, _) => DropAt::After(s),
                (None, Some(&s), _) => DropAt::Before(s),
                (None, None, Some(p)) => DropAt::Into(p),
                (None, None, None) => DropAt::End,
            }
        }
        at => at,
    };
    for &id in ids {
        if let Landing::Move { parent, index } = resolve(lib, id, next) {
            lib.move_doc(id, parent, index);
        }
        next = DropAt::After(id);
    }
    places(lib) != before
}

/// The notes of `m` put back where they were. How many are, and how many
/// stay: gone or moved since, or their old parent is.
fn put_back(lib: &mut Library, m: &LastMoves) -> (Vec<DocId>, usize) {
    let mut waiting: HashSet<DocId> =
        m.notes.iter().filter(|(id, from)| lib.contains(*id) && lib.parent(*id) == m.to && from.is_none_or(|p| lib.contains(p))).map(|(id, _)| *id).collect();
    let mut back = Vec::new();
    for (parent, list) in &m.lists {
        for (i, &id) in list.iter().enumerate() {
            if !waiting.remove(&id) {
                continue;
            }
            // After the nearest note that was above it and is there now.
            let now: Vec<DocId> = siblings(lib, *parent).iter().copied().filter(|&s| s != id).collect();
            let index = list[..i].iter().rev().filter(|s| !waiting.contains(s)).find_map(|s| now.iter().position(|n| n == s)).map_or(0, |i| i + 1);
            if lib.move_doc(id, *parent, index) {
                back.push(id);
            }
        }
    }
    let stay = m.notes.len() - back.len();
    (back, stay)
}

/// "3 notes", or "3 notes and the 4 notes under them".
fn counted(lib: &Library, ids: &[DocId]) -> String {
    let n = ids.len();
    let under: usize = ids.iter().map(|&id| crate::subtree::flat_descendants(lib, &Default::default(), id).len()).sum();
    match under {
        0 => format!("{n} notes"),
        1 => format!("{n} notes and the note under them"),
        u => format!("{n} notes and the {u} notes under them"),
    }
}

fn delete_detail(paired: bool) -> String {
    let back = if crate::trash_ui::on() { "You can restore them from Deleted Notes for 30 days." } else { "This can\u{2019}t be undone." };
    if paired { format!("{back} They\u{2019}re deleted on your iPhone too.") } else { back.to_string() }
}

impl Workspace {
    /// The rows list `slot` shows now, top to bottom.
    fn rows_of(&self, slot: Slot, cx: &App) -> Vec<DocId> {
        match slot {
            Slot::Pinned => crate::sidebar::shown_pinned(self, cx),
            Slot::Tree => crate::sidebar::flat_rows(self, cx).into_iter().map(|r| r.0).collect(),
            Slot::Subtree => self
                .subtree_root(cx)
                .map(|root| crate::subtree::flat_descendants(self.lib(cx), &self.sh(cx).subtree_collapsed, root).into_iter().map(|r| r.0).collect())
                .unwrap_or_default(),
        }
    }

    fn row_sel_in(&self, slot: Slot, cx: &App) -> Option<&RowSel> {
        self.row_sel.as_ref().filter(|s| s.slot == slot && (slot != Slot::Subtree || s.root == self.subtree_root(cx)))
    }

    /// Whether rows are picked in `slot`.
    pub(crate) fn picking(&self, slot: Slot, cx: &App) -> bool {
        self.row_sel_in(slot, cx).is_some()
    }

    pub(crate) fn is_picked(&self, id: DocId, slot: Slot, cx: &App) -> bool {
        self.row_sel_in(slot, cx).is_some_and(|s| s.has(self.lib(cx), id))
    }

    /// The picked rows `slot` shows, top to bottom.
    pub(crate) fn picked(&self, slot: Slot, cx: &App) -> Vec<DocId> {
        let Some(s) = self.row_sel_in(slot, cx) else { return Vec::new() };
        self.rows_of(slot, cx).into_iter().filter(|&id| s.has(self.lib(cx), id)).collect()
    }

    /// Each frame: a picked row that isn't shown any more (folded away,
    /// gone, another note in the right panel) is let go, so what's filled
    /// is what's acted on.
    pub(crate) fn drop_hidden_picks(&mut self, cx: &App) {
        let Some(slot) = self.row_sel.as_ref().map(|s| s.slot) else { return };
        let shown: HashSet<DocId> = self.picked(slot, cx).into_iter().collect();
        if shown.is_empty() {
            self.row_sel = None;
        } else if let Some(s) = self.row_sel.as_mut() {
            s.ids.retain(|id, _| shown.contains(id));
        }
    }

    /// The keys back to the list with the picked rows, for Escape, after
    /// their menu, Move to… or a drag. `false`: none are picked.
    pub(crate) fn keys_to_picks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(slot) = self.row_sel.as_ref().map(|s| s.slot) else { return false };
        // Their list isn't on screen any more (`narrow`).
        if !(if slot == Slot::Subtree { self.fit().list } else { self.sidebar_shown() }) {
            return false;
        }
        let panel = if slot == Slot::Subtree { crate::app::PanelKeys::Subtree } else { crate::app::PanelKeys::Sidebar };
        self.clicked_in_panel(panel, window, cx);
        true
    }

    /// The first picked row of the lists panel `p` has, for its menu's key.
    pub(crate) fn first_pick(&self, p: crate::app::PanelKeys, cx: &App) -> Option<RowKey> {
        let slot = self.row_sel.as_ref()?.slot;
        let here = match p {
            crate::app::PanelKeys::Sidebar => slot != Slot::Subtree,
            crate::app::PanelKeys::Subtree => slot == Slot::Subtree,
            crate::app::PanelKeys::Tabs => false,
        };
        self.picked(slot, cx).first().filter(|_| here).map(|&id| RowKey::Doc(id, slot))
    }

    /// What a drag or the menu of row `id` acts on when it isn't `id`
    /// alone: it's picked, with others.
    pub(crate) fn picked_with(&self, id: DocId, slot: Slot, cx: &App) -> Option<Vec<DocId>> {
        if !self.is_picked(id, slot, cx) {
            return None;
        }
        Some(self.picked(slot, cx)).filter(|p| p.len() > 1)
    }

    /// ⇧-click: every row from the anchor to `id` (from the open note's
    /// row with none picked yet; that row alone when neither is shown).
    pub(crate) fn pick_to(&mut self, id: DocId, slot: Slot, cx: &mut Context<Self>) {
        let rows = self.rows_of(slot, cx);
        let at = |d: DocId| rows.iter().position(|&r| r == d);
        let Some(to) = at(id) else { return };
        let anchor = self.row_sel_in(slot, cx).map(|s| s.anchor).filter(|&a| at(a).is_some()).or(self.current).filter(|&a| at(a).is_some()).unwrap_or(id);
        let from = at(anchor).unwrap_or(to);
        let ids = rows[from.min(to)..=from.max(to)].iter().filter_map(|&d| Some((d, self.lib(cx).slug(d)?.to_string()))).collect();
        self.row_sel = Some(RowSel { slot, root: self.subtree_root(cx), ids, anchor });
        cx.notify();
    }

    /// ⌘-click with rows picked: `id` too, or no longer.
    pub(crate) fn pick_toggle(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(slug) = self.lib(cx).slug(id).map(str::to_string) else { return };
        let Some(s) = self.row_sel.as_mut() else { return };
        if s.ids.remove(&id).is_none() {
            s.ids.insert(id, slug);
        }
        s.anchor = id;
        if s.ids.is_empty() {
            self.row_sel = None;
        }
        cx.notify();
    }

    /// No rows picked any more. `false`: none were.
    pub(crate) fn unpick(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.row_sel.take().is_some();
        if had {
            cx.notify();
        }
        had
    }

    /// `row`'s menu opens: it's about the picked rows, or they're let go.
    pub(crate) fn menu_of(&mut self, row: RowKey, cx: &mut Context<Self>) {
        if !matches!(row, RowKey::Doc(id, slot) if self.is_picked(id, slot, cx)) {
            self.unpick(cx);
        }
    }

    /// `ids` moved to `at` together, in their order: one save, one notice
    /// with one Undo. One note is `move_doc_to`'s.
    pub(crate) fn move_docs_to(&mut self, ids: &[DocId], at: DropAt, reveal: Slot, cx: &mut Context<Self>) -> bool {
        let ids = tops(self.lib(cx), ids);
        if let [id] = ids[..] {
            return self.move_doc_to(id, at, reveal, cx);
        }
        let lib = self.lib(cx);
        let notes: Vec<_> = ids.iter().map(|&id| (id, lib.parent(id))).collect();
        let mut lists: Vec<(Option<DocId>, Vec<DocId>)> = Vec::new();
        for &(_, from) in &notes {
            if !lists.iter().any(|(p, _)| *p == from) {
                lists.push((from, siblings(lib, from).to_vec()));
            }
        }
        if !self.shared.update(cx, |sh, cx| {
            cx.notify();
            place_all(&mut sh.library, &ids, at)
        }) {
            return false;
        }
        let to = self.lib(cx).parent(ids[0]);
        self.show_moved(ids[0], reveal, cx);
        let cut = self.cut_after_move(cx);
        let opened = crate::ai_lock::take_opened_by_move();
        let mut still = Vec::new();
        if !opened.is_empty() {
            crate::persistence::with_conn(|c| still = crate::ai_lock::still_opened_in(c, &opened).unwrap_or_default());
        }
        let lib = self.lib(cx);
        let n = ids.len();
        let under = to.and_then(|p| lib.get(p)).map(|d| learning_skills_core::links::shown_title(&d.title.text)).unwrap_or_default();
        // As for one note: what the AI may read now comes first.
        let opened_words = if cut { None } else { crate::ai_lock_ui::opened_words(lib, &still) };
        let msg = match (to, cut, opened_words) {
            (Some(_), true, _) => format!("Moved {n} notes under \u{201C}{under}\u{201D}, a note locked from AI; their chats were cut."),
            (_, false, Some(words)) => words,
            (Some(_), false, None) => format!("Moved {n} notes to \u{201C}{under}\u{201D}."),
            (None, _, _) => format!("Moved {n} notes to the top level."),
        };
        self.last_move = None;
        self.last_moves = Some(LastMoves { notes, lists, to, cut });
        self.editor.update(cx, |ed, cx| ed.show_move_notice(msg, cx));
        true
    }

    /// The notice's Undo after a move of several: each back at its old
    /// place, in one save. One that's gone or was moved since stays, and
    /// it says so.
    pub(crate) fn undo_moves(&mut self, m: LastMoves, cx: &mut Context<Self>) {
        let (back, stay) = self.shared.update(cx, |sh, cx| {
            cx.notify();
            put_back(&mut sh.library, &m)
        });
        if let Some(&first) = back.first() {
            self.show_moved(first, Slot::Tree, cx);
        }
        let cut_now = self.cut_after_move(cx);
        let mut said = Vec::new();
        match (back.len(), stay) {
            (_, 0) => {}
            (0, _) => said.push("Those notes were moved or deleted since, so nothing was moved back.".to_string()),
            (b, s) => said.push(format!(
                "Moved back {b} of {} notes. The other{} {} moved or deleted since, or what {} under is gone.",
                b + s,
                if s == 1 { "" } else { "s" },
                if s == 1 { "was" } else { "were" },
                if s == 1 { "it was" } else { "they were" },
            )),
        }
        if cut_now {
            said.push("Some are under a note locked from AI again, so the chats were cut.".into());
        } else if m.cut && !back.is_empty() {
            said.push(if stay == 0 { "Moved back. The chats stay cut." } else { "The chats stay cut." }.into());
        }
        if !said.is_empty() {
            self.editor.update(cx, |ed, cx| ed.show_notice(said.join(" "), cx));
        }
    }

    /// Asks once, then deletes `ids` with the notes under them.
    pub(crate) fn delete_docs(&mut self, ids: &[DocId], window: &mut Window, cx: &mut Context<Self>) {
        let ids = tops(self.lib(cx), ids);
        match ids[..] {
            [] => return,
            [id] => {
                self.unpick(cx);
                return self.delete_doc(id, window, cx);
            }
            _ => {}
        }
        let question = format!("Delete {}?", counted(self.lib(cx), &ids));
        let paired = crate::persistence::open().ok().is_some_and(|c| learning_skills_net::pairing::list(&c).is_ok_and(|l| !l.is_empty()));
        let answer = window.prompt(PromptLevel::Warning, &question, Some(&delete_detail(paired)), &crate::app::delete_buttons(), cx);
        let slugs = slugs_of(self.lib(cx), &ids);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.ok();
            let _ = this.update_in(cx, |ws, window, cx| ws.delete_docs_now(&slugs, answer, window, cx));
        })
        .detach();
    }

    fn delete_docs_now(&mut self, slugs: &[String], answer: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::app::chose_delete(answer) {
            self.keys_to_picks(window, cx);
            return;
        }
        // The open note's last words are saved before it goes (`delete_doc_now`).
        self.finish_note(cx);
        self.flush_current(cx);
        // Again: a sync may have moved or deleted one while it asked.
        let now = from_slugs(self.lib(cx), slugs);
        let ids = tops(self.lib(cx), &now);
        if ids.is_empty() {
            return;
        }
        // One never saved (saves are failing) couldn't be brought back.
        if crate::trash_ui::on() && ids.iter().any(|&id| crate::trash_ui::uid_of(id).is_none()) {
            let msg = "Nothing was deleted: your changes aren\u{2019}t saved yet. Try again once they are.";
            self.editor.update(cx, |ed, cx| ed.show_notice(msg.into(), cx));
            return;
        }
        let undo = crate::trash_ui::on().then(|| {
            let uids: Vec<String> = ids.iter().filter_map(|&id| crate::trash_ui::uid_of(id)).collect();
            let line = match ids[..] {
                [id] => {
                    let lib = self.lib(cx);
                    let title = lib.get(id).map(|d| d.title.text.clone()).unwrap_or_default();
                    crate::trash_ui::deleted_line(&title, crate::subtree::flat_descendants(lib, &Default::default(), id).len())
                }
                _ => format!("Deleted {}.", counted(self.lib(cx), &ids)),
            };
            (line, uids)
        });
        self.unpick(cx);
        self.remove_notes_now(&ids, window, cx);
        if let Some((line, uids)) = undo
            && let Some(first) = uids.first().cloned()
        {
            self.undo_is_for(uids);
            self.editor.update(cx, |ed, cx| ed.show_notice_with_undo(line, first, cx));
        }
        self.refresh_trash_everywhere(cx);
        cx.notify();
    }

    /// What a delete's Undo brings back: `uid`, and what was deleted in
    /// the same step.
    pub(crate) fn deleted_with(&mut self, uid: String) -> Vec<String> {
        match self.last_deleted.iter().position(|g| g.first() == Some(&uid)) {
            Some(i) => self.last_deleted.remove(i),
            None => vec![uid],
        }
    }

    /// A delete's Undo, known by its first uid, is for `uids`: an earlier
    /// delete's with that one is over. A few are kept, as each pane's
    /// notice can still show its own.
    pub(crate) fn undo_is_for(&mut self, uids: Vec<String>) {
        self.last_deleted.retain(|g| g.first() != uids.first());
        self.last_deleted.push(uids);
        let over = self.last_deleted.len().saturating_sub(8);
        self.last_deleted.drain(..over);
    }

    /// `ids` pinned at shown position `at`, in their order (`pin_at`).
    pub(crate) fn pin_many_at(&mut self, ids: &[DocId], at: usize, cx: &mut Context<Self>) {
        if let [id] = *ids {
            return self.pin_at(id, at, cx);
        }
        let before = crate::sidebar::shown_pinned(self, cx).into_iter().skip(at).find(|d| !ids.contains(d));
        self.shared.update(cx, |sh, cx| {
            cx.notify();
            sh.pinned.retain(|d| !ids.contains(d));
            let i = before.and_then(|b| sh.pinned.iter().position(|&d| d == b)).unwrap_or(sh.pinned.len());
            sh.pinned.splice(i..i, ids.iter().copied());
        });
        self.persist_pinned(cx);
        cx.notify();
    }
}

/// The menu of a picked row: what's done to all of `ids` (the picked
/// rows, top to bottom).
pub(crate) fn many_menu(ws: &Workspace, ids: Vec<DocId>, slot: Slot, cx: &mut Context<Workspace>) -> Popover {
    let n = ids.len();
    // What a move or a delete is told of: the rest go with them.
    let (move_label, delete_label) = match tops(ws.lib(cx), &ids).len() {
        1 => ("Move to\u{2026}".to_string(), "Delete".to_string()),
        t => (format!("Move {t} Notes to\u{2026}"), format!("Delete {t} Notes")),
    };
    let all_pinned = ids.iter().all(|&id| ws.is_pinned(id, cx));
    let no_ask = ws.chat.read(cx).quiz.is_some() || n > crate::ask_about::MAX_NOTES || ids.iter().any(|&id| crate::quiz::locked(id));
    type Act = fn(&mut Workspace, &[DocId], Slot, &mut Window, &mut Context<Workspace>);
    let item = |elem: &'static str, label: String, icon: &'static str, act: Act| {
        let ids = ids.clone();
        MenuItem::new(elem, label).icon(icon).on_click(cx.listener(move |ws, _: &ClickEvent, window, cx| {
            close_row_menu(ws, window, cx);
            act(ws, &ids, slot, window, cx);
            // Done with them, unless Move to… or the delete's question is
            // still open.
            if ws.move_picker.is_none() && elem != "rows-menu-delete" {
                ws.unpick(cx);
            }
        }))
    };
    Popover::new("rows-menu-pop")
        .child(item("rows-menu-new-tabs", format!("Open {n} Notes in New Tabs"), "panel-top", |ws, ids, _, window, cx| {
            ids.iter().for_each(|&id| ws.open_in_new_tab(id, true, window, cx));
        }))
        .child(item("rows-menu-duplicate", format!("Duplicate {n} Notes"), "copy", |ws, ids, _, window, cx| {
            ids.iter().for_each(|&id| ws.duplicate_doc(id, window, cx));
        }))
        .child(item("rows-menu-move", move_label, "corner-down-right", |ws, ids, slot, window, cx| {
            ws.open_move_many(ids, slot, window, cx);
        }))
        .child(if all_pinned {
            item("rows-menu-pin", "Remove from Pinned".into(), "pin-off", |ws, ids, _, _, cx| {
                ws.shared.update(cx, |sh, cx| {
                    cx.notify();
                    sh.pinned.retain(|d| !ids.contains(d));
                });
                ws.persist_pinned(cx);
                cx.notify();
            })
        } else {
            item("rows-menu-pin", "Add to Pinned".into(), "pin", |ws, ids, _, _, cx| {
                let new: Vec<DocId> = ids.iter().copied().filter(|&id| !ws.is_pinned(id, cx)).collect();
                ws.pin_many_at(&new, usize::MAX, cx);
            })
        })
        .child(
            item("rows-menu-ask", "Ask About These Notes".into(), "message-circle", |ws, ids, _, window, cx| {
                ids.iter().for_each(|&id| ws.ask_about(id, window, cx));
            })
            .disabled(no_ask),
        )
        .child(MenuSeparator::new())
        .child(
            item("rows-menu-delete", delete_label, "trash", |ws, ids, _, window, cx| ws.delete_docs(ids, window, cx)).destructive(true),
        )
}

#[cfg(test)]
#[path = "row_select_tests.rs"]
mod tests;
