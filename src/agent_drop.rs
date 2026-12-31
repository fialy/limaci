//! What the AI panel takes when it's dropped on it, anywhere on the panel:
//! files from the Finder, notes (sidebar rows, a tab) and blocks by their
//! grip (the owner, 2026-12-30). A block becomes the chip Ask About Selection
//! makes; it stays where it is in its note.
//!
//! The panel keeps its colour in every drag. Only while the pointer is over
//! it with something it takes, the message box's edge is darker and 2 wide,
//! and an empty field says what letting go does.

use crate::app::{TabDrag, Workspace};
use crate::editor::{BlockDrag, Picked};
use crate::tree_drag::DragTarget;
use gpui::prelude::*;
use gpui::{Context, Div, DragMoveEvent, ExternalPaths, Pixels, Point, Stateful, Window};
use learning_skills_core::DocId;

/// Something held over the panel.
#[derive(Clone, PartialEq)]
pub(crate) enum Held {
    Files(usize),
    Notes(Vec<DocId>),
    Blocks(BlockDrag),
}

/// The state: what's over the panel, and what the empty field says of it
/// (`None`: the panel doesn't take it, and nothing shows). Read once when
/// it comes over the panel, not at every move: it reads the locks.
#[derive(Default)]
pub(crate) struct Over {
    /// Held with the app's own drag (not a sidebar row, `Workspace::row_drag`).
    dragged: Option<Held>,
    seen: Option<Held>,
    says: Option<&'static str>,
}

fn words(held: &Held, takes: usize) -> &'static str {
    match (held, takes) {
        (Held::Files(_), 1) => "Drop to add this file",
        (Held::Files(_), _) => "Drop to add these files",
        (Held::Notes(_), 1) => "Drop to ask about this note",
        (Held::Notes(_), _) => "Drop to ask about these notes",
        (Held::Blocks(_), 1) => "Drop to ask about this block",
        (Held::Blocks(_), _) => "Drop to ask about these blocks",
    }
}

/// The panel with what it takes.
pub(crate) fn drops(el: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    el.on_drop(cx.listener(|ws, paths: &ExternalPaths, _, cx| ws.hand_over(paths.paths().to_vec(), cx)))
        .on_drop(cx.listener(|ws, d: &TabDrag, window, cx| {
            let id = d.id;
            ws.tab_drop = None;
            cx.defer_in(window, move |ws, window, cx| ws.ask_about(id, window, cx));
        }))
        .on_drop(cx.listener(|_, d: &BlockDrag, window, cx| {
            let d = d.clone();
            cx.defer_in(window, move |ws, window, cx| ws.blocks_dropped_on_ai(&d, window, cx));
        }))
        .on_drag_move(cx.listener(|ws, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
            let held = Held::Files(ev.drag(cx).paths().len());
            ws.held_at(held, ev.event.position, cx);
        }))
        .on_drag_move(cx.listener(|ws, ev: &DragMoveEvent<TabDrag>, _, cx| {
            let id = ev.drag(cx).id;
            if id != crate::tabs::NEW_TAB {
                ws.held_at(Held::Notes(vec![id]), ev.event.position, cx);
            }
        }))
        .on_drag_move(cx.listener(|ws, ev: &DragMoveEvent<BlockDrag>, _, cx| {
            let held = Held::Blocks(ev.drag(cx).clone());
            ws.held_at(held, ev.event.position, cx);
        }))
}

impl Workspace {
    fn held_at(&mut self, held: Held, at: Point<Pixels>, cx: &mut Context<Self>) {
        let held = self.drop_zones.ai.get().is_some_and(|b| b.contains(&at)).then_some(held);
        if held != self.over_ai.dragged {
            self.over_ai.dragged = held;
            cx.notify();
        }
    }

    /// Each frame: what's over the panel now. A drag that ended takes its
    /// own along, also one that ended without a last move (files that left
    /// the window).
    pub(crate) fn see_over_ai(&mut self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() || !self.agent_open {
            self.over_ai.dragged = None;
        }
        let row = self.row_drag.as_ref().filter(|d| d.started && d.at == Some(DragTarget::Ai)).map(|d| Held::Notes(d.ids.clone()));
        let held = row.or_else(|| self.over_ai.dragged.clone());
        if held == self.over_ai.seen {
            return;
        }
        let says = held.as_ref().and_then(|h| Some(words(h, self.ai_takes(h, cx)?)));
        self.over_ai.seen = held;
        if says != self.over_ai.says {
            self.over_ai.says = says;
            self.agent_field.update(cx, |f, cx| f.says_instead(says, cx));
        }
    }

    /// What letting go now does, if the panel takes it: its box shows it.
    pub(crate) fn drop_says(&self) -> Option<&'static str> {
        self.over_ai.says
    }

    /// How many of `held` the panel takes (`None`: nothing).
    fn ai_takes(&self, held: &Held, cx: &Context<Self>) -> Option<usize> {
        let n = match held {
            Held::Files(n) => *n,
            Held::Notes(ids) => ids.iter().filter(|&&id| self.takes_note(id, cx)).count(),
            Held::Blocks(d) => {
                let (id, picked) = self.blocks_held(d, cx)?;
                if self.takes_selection(id, &picked, cx) { d.ids.len() } else { 0 }
            }
        };
        (n > 0).then_some(n)
    }

    /// The blocks `d` carries with what's under each, and the note
    /// they're in.
    fn blocks_held(&self, d: &BlockDrag, cx: &Context<Self>) -> Option<(DocId, Picked)> {
        let (note, editor) = if self.editor.entity_id() == d.editor {
            (self.current, &self.editor)
        } else {
            self.panes.parked.values().find(|p| p.editor.entity_id() == d.editor).map(|p| (p.current, &p.editor))?
        };
        Some((note?, editor.read(cx).blocks_picked(&d.ids)?))
    }

    /// The chip, and the keys in the field for the question. What can't be
    /// asked about says why, as Ask About Selection does.
    fn blocks_dropped_on_ai(&mut self, d: &BlockDrag, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, picked)) = self.blocks_held(d, cx) else { return };
        let before = self.asking_about.len();
        self.ask_about_selection(id, picked, window, cx);
        if self.asking_about.len() > before {
            self.agent_keys_to_field(window, cx);
        }
    }
}
