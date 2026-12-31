//! The tries of one idea or practice session (`crate::tries`), or from
//! before sessions at one line of a video,
//! drawn as one plain group by the first of their blocks; the others' rows are empty. Each
//! stays a block of its own: ↑ and ↓ go from try to try, and what a key,
//! a menu or a drag does, it does to the blocks. The try shown is the
//! chosen one: the one with the caret, if it's in the group. So Delete
//! only ever takes out the try that's seen selected.
//!
//! The recording that runs is drawn the same, in its group's row at once
//! if it's the next try there. That it is one is only drawn: the note has
//! its empty block until it ends, as ever (`recording`).

use super::render::{self, AudioAction};
use super::{Editor, EditorEvent, Key, clip_block};
use crate::clip::ClipView;
use crate::design::{Pointer, color, icons::icon, motion, shape};
use crate::tries::{self, Group, Numbered};
use crate::tries_strip::{self, GAP, LINE, PAD, Strip, dots, number, wave_box};
use crate::video_look::{self, Mark, Tone, Words};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::editor::{Pos, Sel};
use learning_skills_core::{BlockId, BlockKind};
use std::ops::Range;

/// A group is no wider: its strip has more in it than a recording's.
const WIDEST: f32 = 640.;
/// The waveform, and what's beside it, before they go below the numbers.
const SOUND: f32 = 240.;
/// The name, before what's beside it goes below.
const NAME: f32 = 140.;

/// The groups' own state, which no note keeps.
#[derive(Default)]
pub(super) struct Shown {
    /// Tries chosen without the caret in them, the last one last.
    chosen: Vec<BlockId>,
    /// Groups with every number shown, each by a try in it.
    all: Vec<BlockId>,
    /// The mouse is over Stop of this recording, and is pressed there.
    stop: Option<(BlockId, bool)>,
}

/// Record Another Try, at recording `id`.
pub(super) fn another(id: BlockId, cx: &mut Context<Editor>) -> Stateful<Div> {
    div()
        .id(("audio-another", id.0 as usize))
        .debug_selector(move || format!("audio-another-{}", id.0))
        .flex_none()
        .px(px(6.))
        .rounded(px(shape::radius_small()))
        .text_size(px(shape::ui_small()))
        .text_color(color::muted_foreground())
        .cursor_control()
        .hover(|d| d.bg(color::accent_hover()).text_color(color::foreground()))
        .child("Record Another Try")
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |ed, _, window, cx| {
            ed.end_rename(window, cx);
            cx.emit(EditorEvent::Audio(AudioAction::AnotherTry(id)));
        }))
}

impl Editor {
    /// The group block `i` is drawn in.
    pub(super) fn tries_at(&self, i: usize) -> Option<Range<usize>> {
        tries::group_at(&self.core.doc.blocks, i, self.recording)
    }

    /// The blocks drawn in block `i`'s row, for a group or the recording
    /// that runs: the next try after the group's, or, with Record Again,
    /// any of them.
    pub(super) fn row_of(&self, i: usize) -> Option<Range<usize>> {
        let blocks = &self.core.doc.blocks;
        let again = self.recording.and_then(|id| blocks.iter().position(|b| b.id == id)).filter(|a| !blocks[*a].kind.is_recording());
        if let Some(r) = again.and_then(|a| tries::group_at(blocks, a, None)).filter(|r| r.contains(&i)) {
            return Some(r);
        }
        let runs = |i: usize| self.recording.is_some() && self.core.doc.blocks.get(i).is_some_and(|b| Some(b.id) == self.recording);
        if runs(i) {
            let above = i.checked_sub(1).and_then(|a| self.tries_at(a)).filter(|r| self.next_of(r));
            return Some(above.map_or(i, |r| r.start)..i + 1);
        }
        let r = self.tries_at(i)?;
        Some(if runs(r.end) && self.next_of(&r) { r.start..r.end + 1 } else { r })
    }

    /// Whether the recording that runs, right after group `r`, is drawn
    /// with it once it ends.
    fn next_of(&self, r: &Range<usize>) -> bool {
        let blocks = &self.core.doc.blocks;
        let (Some(last), Some(b)) = (blocks.get(r.end - 1), blocks.get(r.end)) else { return false };
        let tried = self.coming.as_ref().and_then(|c| Some(tries::settled(blocks, c.beside, c.tried.clone()?)));
        // Not Record Again's: that one has its take, and its own number.
        b.kind.is_recording() && b.depth == last.depth && tried.zip(Numbered::of(last)).is_some_and(|(t, l)| t.group == l.group && t.n > l.n)
    }

    fn tries_of(&self, id: BlockId) -> Option<Range<usize>> {
        self.tries_at(self.core.doc.blocks.iter().position(|b| b.id == id)?)
    }

    /// The try group `r` shows.
    fn chosen_try(&self, r: &Range<usize>) -> BlockId {
        let ids: Vec<BlockId> = self.core.doc.blocks[r.clone()].iter().map(|b| b.id).collect();
        // Its name is being changed: the field stays.
        if let Some(e) = self.clip_edit.as_ref().filter(|e| ids.contains(&e.id)) {
            return e.id;
        }
        let caret = self.core.sel.map(|s| s.caret.block);
        let plays = self.clips.iter().find(|(id, v)| v.playing && ids.contains(id)).map(|(id, _)| *id);
        let was = || self.tries.chosen.iter().rev().find(|id| ids.contains(id)).copied();
        caret.filter(|id| ids.contains(id)).or(plays).or_else(was).unwrap_or(ids[ids.len() - 1])
    }

    /// What stands for block `id` on screen: the try its group shows, the
    /// one that's being recorded there, or itself.
    pub(crate) fn seen_as(&self, id: BlockId) -> BlockId {
        let row = self.core.doc.blocks.iter().position(|b| b.id == id).and_then(|i| self.row_of(i));
        let Some(r) = row else { return id };
        let runs = self.recording.filter(|rec| self.core.doc.blocks[r.clone()].iter().any(|b| b.id == *rec));
        runs.unwrap_or_else(|| self.chosen_try(&r))
    }

    /// The first block of `id`'s group, whose row it's drawn in.
    pub(super) fn drawn_in(&self, i: usize) -> usize {
        self.row_of(i).map_or(i, |r| r.start)
    }

    /// Try `id` is the one its group shows. With the caret in the group,
    /// the caret goes there: what's shown is what Delete takes.
    pub(super) fn choose_try(&mut self, id: BlockId) {
        let Some(r) = self.tries_of(id) else { return };
        let ids: Vec<BlockId> = self.core.doc.blocks[r].iter().map(|b| b.id).collect();
        self.tries.chosen.retain(|c| !ids.contains(c));
        self.tries.chosen.push(id);
        if self.core.sel.is_some_and(|s| ids.contains(&s.caret.block)) {
            self.core.set_sel(Sel::caret(Pos { block: id, offset: 0 }));
            // Vim's cursor too, out of Visual.
            self.vim_mouse();
        }
    }

    /// Try `id` has just been recorded: it's the one shown, but never out
    /// of a selection.
    pub(crate) fn try_saved(&mut self, id: BlockId) {
        if self.recording == Some(id) {
            self.recording = None;
        }
        if !self.vim.is_visual() && self.core.sel.is_none_or(|s| s.is_collapsed()) {
            self.choose_try(id);
        }
    }

    /// The idea that try `id` is of is called `name`, in all its tries
    /// drawn with it: they stay one group. One undo step. Without a name,
    /// it's called after the try's date. `None`: it's no idea's.
    pub(super) fn rename_idea(&mut self, id: BlockId, name: &str) -> Option<bool> {
        let (b, src) = self.clip(id)?;
        let was = tries::idea_of(b)?;
        let max = tries::name_max(&self.core.doc.blocks, &was);
        let name: String = learning_skills_core::clean_clip_name(name).chars().take(max).collect();
        let name = match name.trim_end() {
            "" => crate::recording::clip_file(src).map_or_else(|| "Recording".into(), |f| crate::clip_name::of_file(&f)),
            n => n.to_string(),
        };
        if name == was {
            return Some(false);
        }
        let blocks = &self.core.doc.blocks;
        let r = tries::group_at(blocks, blocks.iter().position(|b| b.id == id)?, None)?;
        let ids: Vec<BlockId> = blocks[r.clone()].iter().map(|b| b.id).collect();
        let name = tries::free_name(blocks, &name, &ids, max);
        self.core.reset_coalesce();
        self.core.checkpoint();
        for b in &mut self.core.doc.blocks[r] {
            if let Some(t) = Numbered::of(b) {
                b.text = learning_skills_core::RichText::plain(Numbered { group: Group::Idea(name.clone()), ..t }.name());
            }
        }
        Some(true)
    }

    /// Before another try is chosen: a name being changed is saved, and
    /// the note has the keys again.
    fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clip_edit.is_some() {
            self.save_clip_name(cx);
            window.focus(&self.focus, cx);
        }
    }

    /// Where the note's recordings are now (`clip`). A try that has just
    /// started by itself, after the one before it, is the chosen one.
    pub(crate) fn follow_clips(&mut self, clips: Vec<(BlockId, ClipView)>) {
        let playing = |c: &[(BlockId, ClipView)]| c.iter().find(|(_, v)| v.playing).map(|(id, _)| *id);
        let (was, now) = (playing(&self.clips), playing(&clips));
        self.clips = clips;
        let Some(now) = now.filter(|_| was != now) else { return };
        // Not away from a try the caret was moved to meanwhile, nor out of
        // a selection.
        let caret = self.core.sel.map(|s| s.caret.block);
        let selects = self.vim.is_visual() || self.core.sel.is_some_and(|s| !s.is_collapsed());
        let elsewhere = caret.is_some_and(|c| (selects || Some(c) != was) && self.tries_of(now).is_some_and(|r| self.core.doc.blocks[r].iter().any(|b| b.id == c)));
        if !elsewhere {
            self.choose_try(now);
        }
    }

    /// ⌫ just after a group, or ⌦ just before it, would take out a try
    /// that may not be the one shown: it selects that try first. Whether
    /// it did.
    pub(super) fn step_onto_try(&mut self, key: Key) -> bool {
        let Some(at) = self.core.sel.filter(|s| s.is_collapsed()).map(|s| s.caret) else { return false };
        let blocks = &self.core.doc.blocks;
        let Some(i) = blocks.iter().position(|b| b.id == at.block) else { return false };
        // On a try it's the one shown; on a picture, a divider or another
        // recording, that goes.
        if blocks[i].kind.is_atomic() {
            return false;
        }
        let to = match key {
            Key::Backspace | Key::DeleteWordBack | Key::DeleteToLineStart if at.offset == 0 => i.checked_sub(1),
            Key::Delete | Key::DeleteWordForward if at.offset >= blocks[i].text.len() => Some(i + 1),
            _ => None,
        };
        // Record Again's is one of them too, while it runs.
        let is_try = |i: usize| self.tries_at(i).is_some() || (Some(blocks[i].id) == self.recording && Numbered::of(&blocks[i]).is_some());
        let Some(to) = to.filter(|to| *to < blocks.len() && is_try(*to)) else { return false };
        let id = blocks[to].id;
        self.core.set_sel(Sel::caret(Pos { block: id, offset: 0 }));
        self.choose_try(id);
        true
    }

    /// Stop, of recording `id`: the video window's.
    fn stop_button(&self, id: BlockId, live: &tries_strip::Live, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let held = self.tries.stop.filter(|(b, _)| *b == id).map(|(_, press)| press);
        let look = video_look::look(Tone::Red, true, held.is_some(), held == Some(true), motion::reduced());
        let words = Words { label: "Stop", widest: "Record", key: crate::shortcuts::key_of(&crate::recording::ToggleRecording, cx).unwrap_or_default(), mark: Mark::Square };
        let set = move |to: Option<bool>| move |ed: &mut Self, cx: &mut Context<Self>| {
            ed.tries.stop = to.map(|press| (id, press));
            cx.notify();
        };
        let (over, away, down, up) = (set(Some(false)), set(None), set(Some(true)), set(Some(false)));
        let button = video_look::button("audio-stop", words, look, Some(video_look::ring(live.now)), true)
            .on_hover(cx.listener(move |ed, on: &bool, _, cx| if *on { over(ed, cx) } else { away(ed, cx) }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ed, _, _, cx| {
                    cx.stop_propagation();
                    down(ed, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(move |ed, _, _, cx| up(ed, cx)))
            .on_click(cx.listener(move |ed, _, _, cx| {
                ed.tries.stop = None;
                cx.emit(EditorEvent::Audio(AudioAction::StopRecording(id)));
            }));
        div().flex_none().debug_selector(move || format!("audio-stop-{}", id.0)).child(button)
    }

    /// The blocks of `row` (`row_of`), for the first one's row: a group's
    /// tries, and the recording that runs.
    pub(super) fn tries_element(&self, row: Range<usize>, look: render::Look, cx: &mut Context<Self>) -> AnyElement {
        let blocks = &self.core.doc.blocks;
        // The one that's being recorded, and what's recorded.
        let rec = row.clone().find(|i| Some(blocks[*i].id) == self.recording);
        let runs = rec.zip(self.coming.as_ref()).map(|(i, c)| (&blocks[i], &c.live));
        // Record Again: its number, and the take it replaces, are there.
        let again = runs.is_some_and(|(b, _)| !b.kind.is_recording());
        // The tries that are.
        let r = if runs.is_some() && !again { row.start..row.end - 1 } else { row };
        let all: Vec<(BlockId, u32)> = blocks[r.clone()].iter().filter_map(|b| Some((b.id, Numbered::of(b)?.n))).collect();
        // The one shown.
        let id = runs.map_or_else(|| self.chosen_try(&r), |(b, _)| b.id);
        let Some((b, src)) = self.clip(id) else { return div().into_any_element() };
        let BlockKind::Audio { duration_s: len, .. } = b.kind else { return div().into_any_element() };
        let coming = runs.and(self.coming.as_ref()).and_then(|c| c.tried.clone()).map(|t| tries::settled(blocks, self.coming.as_ref().and_then(|c| c.beside), t));
        let tried = coming.or_else(|| Numbered::of(b));
        let name = tried.as_ref().map_or_else(|| crate::clip_name::shown(b, src), |t| t.group.name());
        let idea = tried.as_ref().is_none_or(|t| matches!(t.group, Group::Idea(_)));
        let first = all.first().map_or(id, |(id, _)| *id);
        let chosen = if all.is_empty() || again { id } else { self.chosen_try(&r) };
        let at = all.iter().position(|(i, _)| *i == chosen).unwrap_or(0);
        let view = self.clips.iter().find(|(c, _)| *c == id).map(|(_, v)| *v).unwrap_or_default();
        let file = runs.is_none().then(|| crate::recording::clip_file(src)).flatten();
        // What a key would act on: lit, so it's seen.
        let caret = look.vim_caret.or_else(|| self.frame.sel.filter(|s| s.is_collapsed()).map(|s| s.caret)).map(|p| p.block);
        let lit = |i: usize| caret == Some(blocks[i].id) || self.frame.span.is_some_and(|(si, _, ei, _)| si <= i && i <= ei);
        // Selected: seen on its name, as another recording's.
        let on_it = lit(rec.unwrap_or(r.start + at));
        let any_lit = on_it || r.clone().any(lit);
        #[cfg(test)]
        if let Some((_, live)) = runs {
            clip_block::tests::drawn(id, view, Some(live.time), false, on_it);
        }

        let hover = SharedString::from(format!("tries-{}", first.0));
        let more = div()
            .id(("audio-more", id.0 as usize))
            .debug_selector(move || format!("audio-more-{}", id.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(20.))
            .rounded(px(shape::radius_small()))
            .cursor_control()
            .opacity(0.)
            .group_hover(hover.clone(), |s| s.opacity(1.))
            .when(any_lit, |d| d.opacity(1.))
            .hover(|d| d.bg(color::accent_hover()))
            .aria_label("More")
            .child(icon("ellipsis", 16., color::muted_foreground()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |ed, ev: &ClickEvent, _, cx| ed.open_clip_menu(id, ev.position(), cx)));
        let field = self.clip_edit.as_ref().filter(|e| e.id == chosen || all.iter().any(|(i, _)| *i == e.id)).map(|e| (e.id, e.field.clone()));
        let name = div().min_w_0().px(px(4.)).mx(px(-4.)).rounded(px(shape::radius_small())).when(on_it, |d| d.bg(color::selection())).child(name);
        let label = match field {
            Some((id, f)) => clip_block::name_field(id, f),
            None if idea => div()
                .id(("audio-name", chosen.0 as usize))
                .debug_selector(move || format!("audio-name-{}", chosen.0))
                .flex_1()
                .min_w_0()
                .flex()
                .child(name)
                .on_click(cx.listener(move |ed, ev: &ClickEvent, window, cx| {
                    // The one being recorded has no name to change yet.
                    if ev.click_count() == 2 && ed.recording != Some(chosen) {
                        ed.rename_clip(chosen, window, cx);
                    }
                }))
                .into_any_element(),
            None => div().flex_1().min_w_0().flex().text_size(px(shape::ui_small())).text_color(color::muted_foreground()).child(name).into_any_element(),
        };
        // Where the video was at the try shown.
        let at_time = tried.as_ref().and_then(|t| t.at).map(|s| {
            div()
                .debug_selector(move || format!("try-at-{}", id.0))
                .flex_none()
                .text_size(px(shape::ui_small()))
                .text_color(color::muted_foreground())
                .child(format!("at {}", tries::clock(s)))
        });
        // Too narrow for both, what's beside the name goes below it.
        let beside = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .children(at_time)
            // Stop at the edge, over the time.
            .when(!look.read_only, |d| d.when(idea && runs.is_none(), |d| d.child(another(id, cx))).child(more))
            .when_some(runs, |d, (_, live)| d.child(self.stop_button(id, live, cx)));
        let top = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.))
            .gap_y(px(4.))
            .min_h(px(20.))
            .child(div().flex().flex_grow_1().flex_shrink_1().flex_basis(px(NAME)).min_w_0().child(label))
            .child(beside);

        // What's selected is seen, however many.
        let every = self.frame.span.is_some_and(|(si, _, ei, _)| si < r.end && r.start <= ei) || self.tries.all.iter().any(|a| all.iter().any(|(i, _)| i == a));
        let running = runs.map(|(b, _)| b.id);
        let mut numbers: Vec<AnyElement> = tries::shortened(all.len(), at, every)
            .into_iter()
            .map(|k| match k {
                Some(k) => {
                    let (tid, n) = all[k];
                    if let Some((_, live)) = runs.filter(|(b, _)| b.id == tid) {
                        return tries_strip::coming(n, live).debug_selector(move || format!("try-coming-{}", tid.0)).into_any_element();
                    }
                    // Only the one being recorded is filled meanwhile.
                    let filled = k == at && running.is_none();
                    number(tid, n, filled)
                        .when(!filled && lit(r.start + k), |d| d.bg(color::selection()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        // The rest of the block's menu is the running one's.
                        .when(running.is_some(), |d| {
                            d.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |ed, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    ed.open_clip_menu(tid, ev.position, cx);
                                }),
                            )
                        })
                        .on_click(cx.listener(move |ed, _, window, cx| {
                            ed.end_rename(window, cx);
                            // Only its own Stop may put its take in place
                            // of the one before; so in the video window.
                            if again {
                                return ed.show_notice("You\u{2019}re recording again. Stop that recording first.".into(), cx);
                            }
                            let Some(running) = running else {
                                ed.choose_try(tid);
                                cx.emit(EditorEvent::Audio(AudioAction::Play(tid)));
                                return cx.notify();
                            };
                            // As in the video window: what records is
                            // finished first, so it doesn't hear this.
                            cx.emit(EditorEvent::Audio(AudioAction::StopRecording(running)));
                            cx.emit(EditorEvent::Audio(AudioAction::Play(tid)));
                            // After those, which choose the one just saved.
                            let me = cx.entity();
                            cx.defer(move |cx| {
                                me.update(cx, |ed, cx| {
                                    ed.choose_try(tid);
                                    cx.notify();
                                })
                            });
                        }))
                        .into_any_element()
                }
                None => dots(first)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |ed, _, _, cx| {
                        ed.tries.all.push(first);
                        cx.notify();
                    }))
                    .into_any_element(),
            })
            .collect();
        if let (Some((_, live)), Some(t), false) = (runs, &tried, all.iter().any(|(i, _)| *i == id)) {
            numbers.push(tries_strip::coming(t.n, live).debug_selector(move || format!("try-coming-{}", id.0)).into_any_element());
        }

        let sound: Vec<AnyElement> = match runs {
            Some((_, live)) => vec![
                wave_box(("audio-live", id.0 as usize), 0.).debug_selector(move || format!("audio-live-{}", id.0)).child(crate::wave::live(live.bars.clone())).into_any_element(),
                tries_strip::muted(crate::clip::clock(live.time)).debug_selector(move || format!("audio-time-{}", id.0)).into_any_element(),
            ],
            None => {
                let name = tried.as_ref().map(Numbered::name).unwrap_or_default();
                let last = all.last().map_or(id, |(id, _)| *id);
                let has_file = |id: BlockId| self.clip(id).is_some_and(|(_, src)| crate::recording::clip_file(src).is_some());
                let both = (all.len() > 1 && has_file(first) && has_file(last)).then(|| {
                    div()
                        .id(("tries-both", first.0 as usize))
                        .debug_selector(move || format!("tries-both-{}", first.0))
                        .min_w_0()
                        .truncate()
                        .underline()
                        .text_color(color::muted_foreground())
                        .cursor_control()
                        .hover(|d| d.text_color(color::foreground()))
                        .child("First, then latest")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |ed, _, window, cx| {
                            ed.end_rename(window, cx);
                            ed.choose_try(first);
                            cx.emit(EditorEvent::Audio(AudioAction::Both(first, last)));
                            cx.notify();
                        }))
                        .into_any_element()
                });
                clip_block::player(id, &name, file.as_deref(), view, len, true, cx).into_iter().chain(both).collect()
            }
        };
        let strip = tries_strip::strip(Strip { name: format!("tries-numbers-{}", first.0).into(), numbers, most: None, none: None, sound, least: SOUND });
        let said = runs.map(|(_, live)| {
            let words = tries_strip::recording_words(tried.as_ref().map(|t| t.n), live.time);
            let words = div().flex_1().min_w_0().truncate().text_color(color::foreground()).child(words);
            tries_strip::said(true, words).debug_selector(move || format!("audio-said-{}", id.0))
        });
        // The video window's ground while it records, a little wider than
        // the words: nothing moves sideways when it starts and stops.
        let (edge, ground) = video_look::strip(true);
        let ground = runs.map(|_| {
            div()
                .debug_selector(move || format!("audio-ground-{}", id.0))
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-PAD.0))
                .right(px(-PAD.0))
                .border_t(px(LINE))
                .border_color(edge)
                .bg(ground)
        });

        // For clicks and the caret's place: every try is where the group is.
        let (geom, ids) = (self.images.clone(), all.iter().map(|(i, _)| *i).chain(running).collect::<Vec<_>>());
        let place = canvas(
            move |bounds, _, _| {
                let mut boxes = geom.boxes.borrow_mut();
                for id in ids {
                    boxes.insert(id, bounds);
                }
            },
            |_, _, _, _| {},
        );
        let block = div()
            .id(("tries", first.0 as usize))
            .debug_selector(move || format!("tries-{}", first.0))
            .group(hover)
            .relative()
            .w_full()
            .max_w(px(WIDEST))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .when(runs.is_some(), |d| {
                // While it records, a click beside its buttons does nothing.
                d.pt(px(LINE + PAD.1)).pb(px(PAD.1)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .text_size(px(shape::ui_text()))
            .text_color(color::foreground())
            .children(ground)
            .child(place.absolute().top_0().left_0().size_full())
            // Over the ground.
            .child(div().relative().child(top))
            .child(div().relative().child(strip))
            .children(said.map(|s| s.relative()));
        div().w_full().my(px(render::plain_margin())).pl(px(self.list_place(r.start, b).indent)).child(block).into_any_element()
    }

    /// Whether the recording that runs was drawn in the last frame: the
    /// list draws only the rows on screen, or near it.
    pub(crate) fn sees_recording(&self) -> bool {
        self.recording.is_some_and(|id| self.images.boxes.borrow().contains_key(&id))
    }
}

#[cfg(test)]
#[path = "tries_block_tests.rs"]
mod tests;
