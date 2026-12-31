//! "Other AI changes" (Settings › AI › More AI settings): what the AI did that no chat
//! here shows: through another app's connection, also while Limaci was
//! closed; in a chat that's deleted, on any device; and what can't be
//! matched to its answer any more. Newest first: what it did, the time on hover, and **Undo**, or **Redo**. A
//! click opens the note and lights what changed.
//!
//! What it did in a chat is under that turn's answer (`step_pill`). Both
//! come from the journal (`ai_journal`), so a list and undo can't disagree.
//! Reads and navigation aren't in it; refusals and questions you kept, made
//! outside a chat, are.

use crate::app::Workspace;
use crate::design::tooltip::Tipped;
use crate::design::{Pointer, color, shape};
use gpui::*;
use std::collections::HashSet;

/// Its heading.
pub const HEADING: &str = "Other AI changes";
/// This many first; the rest behind "Show 3 more", never just one.
const FIRST: usize = 5;

/// One line of the list, as it's drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub what: String,
    pub time: String,
    /// `Some(true)`: undone; `Some(false)`: can be undone; `None`:
    /// nothing to undo (a refusal, a question).
    pub undone: Option<bool>,
    /// Undone, and can be made again.
    pub redo: bool,
    /// What its undo, or its redo, couldn't simply put back, said under it.
    pub outcome: Option<String>,
}

/// The changes no chat shows, newest first. `chat`: the open one, whose
/// steps may not be saved yet. Worked out here, not when a chat is
/// deleted: one deleted on the iPhone counts as soon as that's synced.
pub fn rows(lib: &learning_skills_core::Library, chat: &crate::chat::Chat) -> Vec<Row> {
    let open = chat.step_entries();
    // (Read before the journal is held.)
    let kept = in_kept_chats();
    let j = crate::ai_journal::journal();
    // (An entry read back at a start has no turn, whatever made it: only
    // the steps tell.)
    let elsewhere = |e: &crate::ai_journal::Entry| {
        let running = e.turn.is_some_and(|t| chat.under_way(t));
        // Undone with nothing to redo: only for what it has to say.
        !running && !open.contains(&e.id) && !kept.contains(&e.id) && (e.turn.is_none() || e.can_undo()) && (e.turn.is_none() || e.can_redo() || !e.is_undone(lib) || e.said(true).is_some())
    };
    j.entries
        .iter()
        .rev()
        .filter(|e| elsewhere(e))
        .map(|e| (e, e.is_undone(lib)))
        .map(|(e, undone)| Row { id: e.id, what: e.what.clone(), time: crate::ai_journal::clock(e.at), undone: e.can_undo().then_some(undone), redo: e.can_redo(), outcome: e.said(undone) })
        .collect()
}

/// Files' times and sizes, and the changes they point to.
type Read = (Vec<Option<(std::time::SystemTime, u64)>>, std::rc::Rc<HashSet<u64>>);
thread_local! {
    /// As last read, and the files as they were then.
    static KEPT: std::cell::RefCell<Option<Read>> = const { std::cell::RefCell::new(None) };
}

/// The changes a kept chat's steps point to. Asked at every drawing, so
/// read again only when the library or the Undo file was written.
fn in_kept_chats() -> std::rc::Rc<HashSet<u64>> {
    let (lib, undo) = (crate::persistence::db_path(), crate::ai_undo_file::path());
    let log = |p: &std::path::Path| std::path::PathBuf::from(format!("{}-wal", p.display()));
    let of = |p: &std::path::Path| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let now = vec![of(&lib), of(&log(&lib)), of(&undo), of(&log(&undo))];
    if let Some((_, kept)) = KEPT.with_borrow(|k| k.clone()).filter(|(then, _)| *then == now) {
        return kept;
    }
    let read = crate::persistence::kept_step_entries().inspect_err(|e| eprintln!("which changes the chats' steps made couldn't be read: {e}")).unwrap_or_default();
    let read = std::rc::Rc::new(read);
    KEPT.set(Some((now, read.clone())));
    read
}

impl Workspace {
    /// A line clicked: its note opened, the blocks it changed tinted.
    pub(crate) fn show_ai_entry(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = crate::ai_journal::journal().entries.iter().find(|e| e.id == id).cloned() else { return };
        let Some(note) = e.notes.iter().map(|t| t.id).find(|&n| self.lib(cx).contains(n)) else { return };
        self.open(note, window, cx);
        self.light_changes(note, &[id], cx);
    }

    /// What the changes `ids` did in `note` lit there, if it's the open one.
    pub(crate) fn light_changes(&mut self, note: learning_skills_core::DocId, ids: &[u64], cx: &mut Context<Self>) {
        if self.current != Some(note) {
            return;
        }
        let blocks: Vec<_> = crate::ai_journal::journal().entries.iter().filter(|e| ids.contains(&e.id)).flat_map(|e| e.changed_blocks(note)).collect();
        self.editor.update(cx, |ed, cx| {
            ed.light_blocks(blocks, crate::editor::wikilink::HIGHLIGHT, cx);
        });
        cx.notify();
    }
}

/// The list, when there's anything in it: for Settings › More AI settings.
pub fn list(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let rows = rows(ws.lib(cx), ws.chat.read(cx));
    if rows.is_empty() {
        return None;
    }
    let all = rows.len();
    let most = if ws.other_changes_open || all <= FIRST + 1 { all } else { FIRST };
    let list = rows.into_iter().take(most).map(|r| {
        let id = r.id;
        let undone = r.undone == Some(true);
        let plain = r.what.clone();
        let what = if undone { crate::agent_panel::undone(&r.what) } else { r.what };
        let undo = (r.undone == Some(false)).then(|| {
            crate::agent_panel::undo_word(("ai-activity-undo", id as usize), format!("Undo: {what}"), vec![id], cx).debug_selector(move || format!("ai-activity-undo-{id}"))
        });
        let redo = r.redo.then(|| {
            crate::agent_panel::redo_word(("ai-activity-redo", id as usize), format!("Redo: {plain}"), vec![id], cx).debug_selector(move || format!("ai-activity-redo-{id}"))
        });
        let words = div()
            .id(("ai-activity-row", id as usize))
            .debug_selector(move || format!("ai-activity-row-{id}"))
            .flex_1()
            .min_w_0()
            .px(px(4.))
            .rounded(px(shape::radius()))
            .child(what.clone())
            .tip_wrapped(r.time);
        // (A refusal or a question has no note to open.)
        let words = if r.undone.is_some() {
            words.role(gpui::Role::Button).aria_label(format!("{what}. Opens the note")).cursor_control().hover(|d| d.bg(color::muted())).on_click(cx.listener(move |ws, _, window, cx| {
                crate::settings_overlay::close_settings(ws, window, cx);
                ws.show_ai_entry(id, window, cx);
            }))
        } else {
            words
        };
        div()
            .flex()
            .flex_col()
            .child(div().flex().items_center().gap(px(8.)).child(words).children(undo).children(redo))
            .children(r.outcome.map(|o| {
                div().debug_selector(move || format!("ai-activity-outcome-{id}")).pl(px(4.)).text_size(px(shape::ui_caption())).text_color(color::muted_foreground()).child(crate::step_pill::under_undone(&o))
            }))
            .into_any_element()
    });
    let list: Vec<AnyElement> = list.collect();
    let more = (all > FIRST + 1).then(|| {
        div()
            .id("ai-activity-more")
            .debug_selector(|| "ai-activity-more".into())
            .role(gpui::Role::Button)
            .self_start()
            .px(px(4.))
            .rounded(px(shape::radius()))
            .cursor_control()
            .hover(|d| d.bg(color::muted()))
            .child(if most == all { "Show fewer".to_string() } else { format!("Show {} more", all - most) })
            .on_click(cx.listener(|ws, _, _, cx| {
                ws.other_changes_open = !ws.other_changes_open;
                cx.notify();
            }))
    });
    Some(div().debug_selector(|| "ai-activity".into()).flex().flex_col().gap(px(4.)).text_size(px(shape::ui_small())).children(list).children(more).into_any_element())
}

#[cfg(test)]
#[path = "ai_activity_tests.rs"]
mod tests;
