//! A note without a title gets one from its first line of words, once
//! something is typed or pasted in its text. The title follows that line
//! while the caret is in it, and then stays. Only typing in an editor
//! counts: what a sync round, the AI or another window puts there is in
//! step with the library already (`synced_rev`).

use super::Workspace;
use crate::first_words::{FirstLine, first_line, has_words, unseen_links};
use gpui::{App, Context, EntityId};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Document};
use std::collections::HashMap;
use std::ops::Range;

/// The titles made here in this session, by their note's slug (a deleted
/// note's id can be another note's later).
#[derive(Default)]
pub struct AutoTitles(HashMap<String, Auto>);

#[derive(Default)]
struct Auto {
    /// The title as last made here; empty once the words were deleted
    /// again. Another one in the note isn't ours.
    title: String,
    /// The title the links to the note show.
    in_links: String,
    /// The editor, and the block with the caret, whose first line the
    /// title still follows.
    follows: Option<(EntityId, BlockId)>,
    /// Typed in this editor, but the title waits (`Workspace::title_waits`).
    owed: Option<EntityId>,
    /// The note was named since: kept only until its links show that.
    given: bool,
    /// The AI wrote in its note: ⌘Z and ⇧⌘Z can bring its words.
    ai: bool,
}

impl Auto {
    /// `title` is the one made here.
    fn is(&self, title: &str) -> bool {
        !self.given && self.title == title
    }

    /// The links to the note don't show its title yet.
    fn links_due(&self) -> bool {
        self.follows.is_none() && (self.given || self.title != self.in_links)
    }
}

impl AutoTitles {
    /// Note `slug` was named: that title isn't ours.
    pub(crate) fn named(&mut self, slug: &str) {
        if let Some(a) = self.0.get_mut(slug) {
            (a.given, a.follows, a.owed) = (true, None, None);
        }
    }
}

/// When a title is made.
#[derive(Clone, Copy, PartialEq)]
enum When {
    /// After a change in the editor.
    Typed,
    /// Before a save in the middle of something else.
    Saved,
    /// The note, its pane or its window is left: nothing waits.
    Left,
}

/// The words in `blocks`, but for the names of pictures, files and
/// recordings: a change of anything else isn't typing in the text.
fn text_of(blocks: &[Block], out: &mut String) {
    for b in blocks {
        match &b.kind {
            BlockKind::Image { .. } | BlockKind::File { .. } | BlockKind::Audio { .. } => continue,
            BlockKind::Table(t) => t.rows.iter().flatten().for_each(|c| out.push_str(&c.text.text)),
            _ => out.push_str(&b.text.text),
        }
        text_of(&b.children, out);
    }
}

fn words_of(d: &Document) -> String {
    let mut s = String::new();
    text_of(&d.blocks, &mut s);
    s
}

impl Workspace {
    /// The AI wrote in note `id`: its title follows no line any more, and
    /// ⌘Z then ⇧⌘Z of those words gives it none.
    pub(crate) fn ai_wrote(&mut self, id: DocId, cx: &mut App) {
        let Some(slug) = self.lib(cx).slug(id).map(str::to_string) else { return };
        if self.sh(cx).auto_titles.0.contains_key(&slug) {
            self.shared.update(cx, |sh, _| {
                if let Some(a) = sh.auto_titles.0.get_mut(&slug) {
                    (a.follows, a.owed) = (None, None);
                    a.given |= a.title.is_empty();
                    a.ai = true;
                }
            });
        }
    }

    /// The pane's editor changed or its caret moved, before that's saved.
    pub(super) fn title_from_typing(&mut self, cx: &mut App) {
        self.make_title(When::Typed, cx);
    }

    /// The same, where an edit is saved before its editor was heard.
    pub(super) fn title_before_save(&mut self, cx: &mut App) {
        self.make_title(When::Saved, cx);
    }

    /// The same, where the window goes at once.
    pub(super) fn title_before_leaving(&mut self, cx: &mut App) {
        self.make_title(When::Left, cx);
    }

    /// The note open here is left, or its title is about to be typed: the
    /// title made from its text stays as it is now.
    pub(crate) fn settle_title(&mut self, cx: &mut Context<Self>) {
        self.make_title(When::Left, cx);
        self.save_current(cx);
        let me = self.editor.entity_id();
        self.stop_following(cx, |ed, _, _, _| ed == me);
        self.titles_into_links(cx);
    }

    /// After the pane's note was saved: a title whose line the caret has
    /// left stays, and the links to its note show it.
    pub(super) fn title_after_typing(&mut self, cx: &mut Context<Self>) {
        if self.sh(cx).auto_titles.0.values().all(|a| a.follows.is_none()) {
            return self.titles_into_links(cx);
        }
        let ed = self.editor.read(cx);
        let me = self.editor.entity_id();
        let caret = ed.core.sel.map(|s| s.caret);
        let line = self.first_line(None, cx);
        let title = ed.core.doc.title.text.clone();
        let here = self.current.and_then(|id| self.lib(cx).slug(id)).map(str::to_string);
        self.stop_following(cx, |editor, slug, made, block| {
            let on_line = caret.is_some_and(|c| c.block == block && line.as_ref().is_none_or(|l| l.block != block || c.offset <= l.end));
            editor == me && !(here.as_deref() == Some(slug) && made == title && on_line)
        });
        self.titles_into_links(cx);
    }

    fn stop_following(&mut self, cx: &mut App, left: impl Fn(EntityId, &str, &str, BlockId) -> bool) {
        if self.sh(cx).auto_titles.0.values().all(|a| a.follows.is_none()) {
            return;
        }
        self.shared.update(cx, |sh, _| {
            for (slug, a) in &mut sh.auto_titles.0 {
                a.follows = a.follows.filter(|&(ed, block)| !left(ed, slug, &a.title, block));
            }
        });
    }

    /// Links that show a title from before this one (or "Untitled"). Not
    /// during a round: a note saved for its link then could go over words
    /// the round stored in it. After it, then. Nor while a title is typed.
    pub(crate) fn titles_into_links(&mut self, cx: &mut Context<Self>) {
        if self.renaming.is_some_and(|id| id != crate::tabs::NEW_TAB) || self.sh(cx).round_under_way() || !self.sh(cx).auto_titles.0.values().any(Auto::links_due) {
            return;
        }
        let due: Vec<(DocId, String, String)> = self.shared.update(cx, |sh, _| {
            let (lib, mut due) = (&sh.library, vec![]);
            sh.auto_titles.0.retain(|slug, a| {
                if !a.links_due() {
                    return true;
                }
                // The title it has: one given meanwhile, too.
                let now = lib.id_for_slug(slug).and_then(|id| Some((id, lib.get(id)?.title.text.clone())));
                if let Some((id, now)) = now {
                    due.push((id, std::mem::replace(&mut a.in_links, a.title.clone()), now));
                }
                !a.given
            });
            due
        });
        for (id, old, now) in due.iter().filter(|(_, old, now)| old != now) {
            self.retitle_links_to(*id, old, now, cx);
        }
        self.persist_structure(cx);
    }

    /// Note `d`, not the one in front here, has a link that shows another
    /// title now, in the library: the editors that show it too, in every
    /// pane and window (`retitle`). One in step with the library stays so.
    pub(crate) fn links_in_panes(&mut self, d: DocId, retitle: impl Fn(&mut Vec<Block>) -> bool + 'static, cx: &mut Context<Self>) {
        self.edit_panes_of(d, &retitle, cx);
        let me = cx.entity_id();
        cx.defer(move |cx| crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.edit_panes_of(d, &retitle, cx)));
    }

    /// The title waits: an accent or a word is being composed in the
    /// first line, or a menu's `/query` or `[[title` is typed there.
    fn title_waits(&self, line: Option<&FirstLine>, cx: &App) -> bool {
        let ed = self.editor.read(cx);
        let Some((block, _)) = ed.composing().or_else(|| ed.typed_for_a_menu()) else { return false };
        fn ids(blocks: &[Block], out: &mut Vec<BlockId>) {
            for b in blocks {
                out.push(b.id);
                ids(&b.children, out);
            }
        }
        // A line made code meanwhile, say, gives no title to wait for.
        if ed.core.doc.blocks.iter().any(|b| b.id == block && !has_words(&b.kind)) {
            return false;
        }
        let mut all = vec![];
        ids(&ed.core.doc.blocks, &mut all);
        let at = |id: BlockId| all.iter().position(|&b| b == id);
        // Above the first words too: they'd not be the first much longer.
        at(block).is_some_and(|b| line.and_then(|l| at(l.block)).is_none_or(|l| b <= l))
    }

    /// Note `id`'s title is being typed in its field, here or (when they
    /// can be asked) in another window.
    fn title_is_typed(&self, id: DocId, when: When, cx: &mut App) -> bool {
        let mut typed = self.renaming == Some(id);
        // Only where no other window's update can be under way.
        if when == When::Typed
            && let Some(me) = self.me
        {
            crate::shared::for_other_windows(cx, me, |ws, _, _| typed |= ws.renaming == Some(id));
        }
        typed
    }

    /// Titles a round stored that this window hasn't heard of yet, for
    /// notes whose own title here is empty or only made from their words:
    /// those win. Before any save of the whole library: that writes the
    /// titles of notes only moved, too, and would put ours over them.
    pub(crate) fn take_given_titles(&mut self, cx: &mut App) {
        // One read of the titles, not one for each note.
        let mut stored: HashMap<u64, String> = HashMap::new();
        crate::persistence::with_conn(|c| {
            let rows = c.prepare("SELECT id, title FROM cards").and_then(|mut s| s.query_map([], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>());
            stored.extend(rows.unwrap_or_default());
        });
        let lib = self.lib(cx);
        let ids = stored.iter().filter(|(id, t)| lib.saved_card(DocId(**id)).is_some_and(|c| c.title != **t)).map(|(id, _)| DocId(*id)).collect();
        self.take_titles_for(ids, cx);
    }

    /// The same for note `id`, about to be saved alone.
    pub(crate) fn take_given_title(&mut self, id: DocId, cx: &mut App) {
        self.take_titles_for(vec![id], cx);
    }

    fn take_titles_for(&mut self, ids: Vec<DocId>, cx: &mut App) {
        let lib = self.lib(cx);
        let auto = &self.sh(cx).auto_titles;
        let mut given: Vec<(DocId, String, String)> = vec![];
        for id in ids {
            let (Some(slug), Some(doc)) = (lib.slug(id), lib.get(id)) else { continue };
            let Some(saved) = lib.saved_card(id).map(|c| c.title.as_str()) else { continue };
            let ours = doc.title.text.as_str();
            let never_named = ours.trim().is_empty() && saved.trim().is_empty();
            if !never_named && !auto.0.get(slug).is_some_and(|a| a.is(ours)) {
                continue;
            }
            let mut stored = None;
            crate::persistence::with_conn(|c| stored = c.query_row("SELECT title FROM cards WHERE slug = ?", [slug], |r| r.get::<_, String>(0)).ok());
            if let Some(t) = stored.filter(|t| t != saved && t != ours && !t.trim().is_empty()) {
                given.push((id, slug.to_string(), t));
            }
        }
        if given.is_empty() {
            return;
        }
        self.shared.update(cx, |sh, cx| {
            cx.notify();
            for (id, slug, title) in &given {
                let clean = !sh.library.is_dirty(*id);
                sh.library.title_given(*id);
                sh.library.set_title(*id, title.as_str());
                sh.auto_titles.named(slug);
                // It's stored already. Saved for this alone, the note would
                // go whole over the text the round stored with it.
                if clean {
                    if let Some(mut card) = sh.library.saved_card(*id).cloned() {
                        card.title = title.clone();
                        sh.library.set_saved_card(*id, card);
                    }
                    sh.library.mark_clean(*id);
                }
            }
        });
        for (id, _, title) in &given {
            self.title_in_panes(*id, title, true, cx);
        }
        // At the end of this update: a save can run inside another
        // window's.
        let Some(me) = self.me else { return };
        cx.defer(move |cx| {
            crate::shared::for_other_windows(cx, me, |ws, _, cx| {
                for (id, ..) in &given {
                    // As it is by then: the AI can have renamed it since.
                    if let Some(title) = ws.lib(cx).get(*id).map(|d| d.title.text.clone()) {
                        ws.title_in_panes(*id, &title, true, cx);
                    }
                }
            })
        });
    }

    /// The first line of the note in the editor, without `menu` (the
    /// `/query` of one that's open) and links the AI may not see.
    fn first_line(&self, menu: Option<(BlockId, Range<usize>)>, cx: &App) -> Option<FirstLine> {
        let lib = self.lib(cx);
        first_line(&self.editor.read(cx).core.doc.blocks, &|b| {
            let mut cut = unseen_links(lib, &|| crate::ai_lock::access().ok(), b);
            cut.extend(menu.iter().filter(|(id, _)| *id == b.id).map(|(_, r)| r.clone()));
            cut
        })
    }

    fn make_title(&mut self, when: When, cx: &mut App) {
        let Some(id) = self.current else { return };
        let me = self.editor.entity_id();
        let Some(slug) = self.lib(cx).slug(id).map(str::to_string) else { return };
        let edited = self.editor.read(cx).core.revision() != self.synced_rev;
        let owed = self.sh(cx).auto_titles.0.get(&slug).is_some_and(|a| a.owed == Some(me));
        if !edited && !owed {
            return;
        }
        let title = self.editor.read(cx).core.doc.title.text.clone();
        let auto = self.sh(cx).auto_titles.0.get(&slug);
        let ours = auto.is_some_and(|a| a.is(&title));
        let follows = ours && auto.is_some_and(|a| a.follows.is_some_and(|(ed, _)| ed == me));
        // Named by someone since: theirs from here on.
        if auto.is_some() && !ours {
            self.shared.update(cx, |sh, _| sh.auto_titles.named(&slug));
        }
        let untitled = title.trim().is_empty();
        if !untitled && !ours {
            return;
        }
        let ed = self.editor.read(cx);
        let saved = self.lib(cx).get(id);
        // A name the library has and this editor hasn't yet.
        if saved.is_some_and(|d| d.title.text != title && !d.title.text.trim().is_empty()) {
            return;
        }
        // An older note without one: only its text typed in counts, and
        // not ⌘Z or ⇧⌘Z, which give back what was there.
        if untitled && !ours && (ed.core.at_history_step() || saved.is_some_and(|d| words_of(d) == words_of(&ed.core.doc))) {
            return;
        }
        let mut line = self.first_line(None, cx);
        // It stays, but for one left without any words.
        if !untitled && !follows && !owed && !words_of(&ed.core.doc).trim().is_empty() {
            return;
        }
        let waits = self.title_waits(line.as_ref(), cx) && when != When::Left;
        if self.title_is_typed(id, when, cx) || waits {
            self.shared.update(cx, |sh, _| sh.auto_titles.0.entry(slug).or_insert_with(|| Auto { title: title.clone(), in_links: title, ..Auto::default() }).owed = Some(me));
            return;
        }
        if let Some(typed) = self.editor.read(cx).typed_for_a_menu() {
            line = self.first_line(Some(typed), cx);
        }
        // Its line became code, say: the words are still there. (While a
        // menu was open it may follow no line: the caret's, then.)
        let ed = self.editor.read(cx);
        let followed = self.sh(cx).auto_titles.0.get(&slug).and_then(|a| a.follows).map(|(_, b)| b).or(ed.core.sel.map(|s| s.caret.block)).and_then(|b| ed.core.doc.blocks.iter().find(|x| x.id == b));
        if line.is_none() && !untitled && followed.is_some_and(|b| !has_words(&b.kind) && !b.text.text.trim().is_empty()) {
            self.shared.update(cx, |sh, _| {
                if let Some(a) = sh.auto_titles.0.get_mut(&slug) {
                    (a.follows, a.owed) = (None, None);
                }
            });
            return;
        }
        let new = line.as_ref().map(|l| l.title.clone()).unwrap_or_default();
        let ed = self.editor.read(cx);
        let redo = ed.core.at_history_step();
        let caret = ed.core.sel.map(|s| s.caret);
        let on_line = caret.filter(|c| line.as_ref().is_none_or(|l| l.block == c.block && c.offset <= l.end));
        self.shared.update(cx, |sh, _| {
            let a = sh.auto_titles.0.entry(slug).or_insert_with(|| Auto { in_links: title.clone(), ..Auto::default() });
            a.given = false;
            a.title = new.clone();
            // A redo can bring the AI's words into the line next.
            a.follows = on_line.filter(|_| !(redo && a.ai)).map(|c| (me, c.block));
            a.owed = None;
            sh.library.set_automatic_title(id, new.as_str());
        });
        if new != title {
            self.editor.update(cx, |ed, cx| {
                ed.core.rename(&new);
                cx.notify();
            });
        }
    }
}

#[cfg(test)]
#[path = "auto_title_tests.rs"]
mod tests;
