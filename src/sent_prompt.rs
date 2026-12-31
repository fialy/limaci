//! Your messages in the AI panel, as one window shows them.
//!
//! **Held.** A message sent from here goes to the top of the transcript's
//! room and stays there while its answer grows under it, past the bottom
//! edge too: he reads from the start of the answer, and nothing scrolls
//! under him (the owner, 2026-12-27). Scrolling lets go of it. "↓", or
//! scrolling by hand to the very end of an answer that outgrew the room,
//! follows the end from there.
//!
//! **Folded.** A message of `FOLDS_FROM` rows or more, as laid out at the
//! panel's width, shows its first `SHOWN`, the last of them fading into the
//! bubble, and "Show more". A view only: the AI, Copy and the stored chat
//! have every word, and what's open is this window's and isn't stored.
//!
//! The way it gets there, from behind the field, is `sent_lift`.

use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::design::{Pointer, color, shape};
use crate::editor::Editor;
use crate::editor::text::{TextSpec, rows_in};
use crate::tree_drag::Area;
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::RichText;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// The bubble: its padding and corners. Its text has a paragraph's margin
/// too (`plain_margin`): 10 above and below it, a waiting question's own.
pub(crate) const PAD_X: f32 = 12.;
pub(crate) const PAD_Y: f32 = 4.;
pub(crate) const RADIUS: f32 = 12.;

/// A folded message shows this many rows.
pub(crate) const SHOWN: usize = 6;
/// And folds from this many: "Show more" never opens a row or two only.
pub(crate) const FOLDS_FROM: usize = 9;
/// The rows that fade.
const FADING: usize = 2;
/// "Show more" and "Show less": the row, and the gap above it.
const FOOT: f32 = 22.;
const FOOT_GAP: f32 = 2.;
const MORE: &str = "Show more";
const LESS: &str = "Show less";

/// This window's part of it.
#[derive(Default)]
pub(crate) struct Sent {
    /// The line of the last message sent from this window, while it's the
    /// chat's last one.
    turn: Option<usize>,
    /// A question that waited and went by itself: the chat doesn't jump to
    /// it. Laid out in the turn it waited in, so nothing moves as it goes,
    /// and held, the end stays in view until it has reached the top.
    came: Option<Came>,
    /// The view stays on it. (A cell: the bar's thumb tells nobody, so
    /// that it was moved is found out while drawing.)
    pub held: Rc<Cell<bool>>,
    /// His last scroll was up, or he opened a message since: he's reading
    /// here, even with the end still in view.
    up: Rc<Cell<bool>>,
    /// Where the transcript was last laid out while held.
    at: Rc<Cell<Option<Pixels>>>,
    /// The long messages opened, by line.
    open: HashSet<usize>,
    /// "Show more"s, each a button Tab reaches (`tab`).
    focus: RefCell<HashMap<usize, FocusHandle>>,
    /// An empty chat's own buttons, which Tab reaches too.
    chips: RefCell<Vec<FocusHandle>>,
    /// Where each was drawn in this frame, if it was.
    feet: RefCell<BTreeMap<usize, Area>>,
    /// Where each bubble was last drawn.
    bubbles: RefCell<HashMap<usize, Area>>,
    /// And the composer's card (inside its 1pt border).
    pub composer: Area,
    /// How tall the message field in it is.
    pub size: crate::field_size::FieldSize,
    pub flight: RefCell<Option<Rc<crate::sent_lift::Flight>>>,
}

/// `Sent::came`: its line, the one the turn it's laid out in starts with,
/// and how far down the transcript it was last drawn.
struct Came {
    line: usize,
    turn: usize,
    down: Rc<Cell<Option<Pixels>>>,
}

impl Sent {
    /// The line the last turn starts with: your last message, or the one a
    /// question that waited followed.
    pub(crate) fn turn_start(&self, last: Option<usize>) -> Option<usize> {
        match &self.came {
            Some(c) if Some(c.line) == last => Some(c.turn),
            _ => last,
        }
    }

    pub(crate) fn chip_focus(&self, i: usize, cx: &App) -> FocusHandle {
        let mut chips = self.chips.borrow_mut();
        while chips.len() <= i {
            chips.push(cx.focus_handle().tab_stop(true));
        }
        chips[i].clone()
    }

    /// He scrolled by hand (up: `dy` over 0). Down at the end moves
    /// nothing, and lets go of nothing.
    pub fn scrolled(&self, dy: f32, scroll: &ScrollHandle) {
        // (Told before the view moves, or after.)
        let moved = self.at.get().is_some_and(|y| y != place(scroll));
        if self.held.get() && (dy > 0. || dy < 0. && (moved || to_go(scroll) > px(1.))) {
            self.held.set(false);
            // The view moves under it: the bubble is there at once.
            self.land();
        }
        if dy != 0. {
            self.up.set(dy > 0.);
        }
    }

    /// He opened something in the chat: that stays where it is, so the end
    /// isn't followed until a question that waited is at the top.
    pub fn stay(&self) {
        if self.came.is_some() {
            self.held.set(false);
            self.up.set(true);
        }
    }

    /// The last message isn't one to hold.
    pub fn let_go(&mut self) {
        self.turn = None;
        self.held.set(false);
        self.land();
    }

    /// The lift is over: the bubble is there.
    pub fn land(&self) {
        self.flight.take();
    }

    /// Before each layout: the held message at the top again, whatever
    /// changed above it, unless the bar's thumb moved the view.
    pub fn hold(&self, scroll: &ScrollHandle, any: bool) {
        if !self.held.get() {
            return;
        }
        if !any || self.at.get().is_some_and(|y| y != place(scroll)) {
            self.held.set(false);
            return self.land();
        }
        if let Some(c) = &self.came {
            // Its top at the room's, or the end: the nearer (the offset is
            // kept to the end as it's laid out).
            match c.down.get() {
                Some(down) => scroll.set_offset(point(scroll.offset().x, -down)),
                None => scroll.scroll_to_bottom(),
            }
            return;
        }
        // The last turn is the scroll area's second child.
        scroll.scroll_to_top_of_item(1);
    }

    /// Drawn after the transcript: where it was laid out, for `hold`. And
    /// whether that's its end: this frame was drawn as if `at_bottom`, from
    /// the one before, so when it isn't so one more puts "\u{2193}" right.
    pub fn note_place(&self, scroll: &ScrollHandle, at_bottom: bool) -> impl IntoElement + use<> {
        let (at, held, up, scroll) = (self.at.clone(), self.held.clone(), self.up.clone(), scroll.clone());
        let came = self.came.as_ref().map(|c| (self.bubble(c.line), c.down.clone()));
        canvas(
            move |_, window, _| {
                let y = scroll.offset().y;
                if let Some((bubble, down)) = &came {
                    let now = bubble.get().map(|b| b.top() - px(crate::agent_panel::TOP_GAP) - scroll.bounds().top() - y);
                    // What's above it changed its height: held by it at once.
                    if down.replace(now) != now && held.get() {
                        window.request_animation_frame();
                    }
                }
                // Down again, by the bar's thumb too.
                if !held.get() && at.get().is_some_and(|was| y < was) {
                    up.set(false);
                }
                at.set(Some(y));
                if crate::agent_panel::at_bottom(&scroll) != at_bottom {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }

    pub fn bubble(&self, i: usize) -> Area {
        self.bubbles.borrow_mut().entry(i).or_default().clone()
    }

    /// Lines that went take what was open of them along.
    pub fn keep(&mut self, log: &[Line]) {
        let his = |i: &usize| matches!(log.get(*i), Some(Line::User(_)));
        self.open.retain(his);
        self.feet.borrow_mut().retain(|i, _| his(i));
    }

    /// Message `i` opened, if it's a long one.
    pub fn unfold(&mut self, i: usize) {
        self.open.insert(i);
    }

    pub fn fold(&mut self, i: usize) {
        self.open.remove(&i);
    }
}

/// Where the transcript will be drawn: a wheel's turn past an end is taken
/// back only when it's laid out.
fn place(scroll: &ScrollHandle) -> Pixels {
    scroll.offset().y.max(-scroll.max_offset().y).min(px(0.))
}

/// How far the transcript is from its end.
fn to_go(scroll: &ScrollHandle) -> Pixels {
    scroll.max_offset().y + scroll.offset().y
}

/// The transcript is at its very end, and the last turn is taller than the
/// room: he scrolled there, as an answer that grows under a view that
/// stays never is.
fn at_the_end_by_hand(scroll: &ScrollHandle) -> bool {
    to_go(scroll) <= px(1.) && scroll.bounds_for_item(1).is_some_and(|t| t.size.height > scroll.bounds().size.height + px(1.))
}

impl Workspace {
    /// A message was sent from here: to the room's top, and held there.
    pub(crate) fn hold_sent(&mut self, from: Option<crate::sent_lift::Start>, cx: &mut Context<Self>) {
        self.sent.turn = self.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::User(_)));
        self.sent.came = None;
        self.sent.held.set(true);
        self.sent.up.set(false);
        self.sent.at.set(None);
        self.sent.flight.replace(from.zip(self.sent.turn).map(|(from, line)| Rc::new(from.to(line))));
        self.agent_follow = false;
        // The next frame puts it at the top exactly (`hold`). That's the
        // end too, for now: so already here, for what asks before it's
        // laid out (the rings above the field, the arrow).
        let at = self.agent_scroll.offset();
        self.agent_scroll.set_offset(point(at.x, -self.agent_scroll.max_offset().y));
        self.agent_pace.stop();
    }

    /// A waiting question went by itself (`Sent::came`). Scrolled up to
    /// read, nothing moves at all.
    pub(crate) fn waiting_went(&mut self, cx: &mut Context<Self>) {
        self.unmark_found(cx);
        self.chat_seen = self.chat.read(cx).mark();
        let mut his = self.chat.read(cx).agent_log.iter().enumerate().filter(|(_, l)| matches!(l, Line::User(_))).map(|(i, _)| i).rev();
        let Some(line) = his.next() else { return };
        let turn = self.sent.turn_start(his.next()).unwrap_or(line);
        let stays = crate::agent_panel::at_bottom(&self.agent_scroll);
        self.sent.bubble(line).set(None);
        self.sent.land();
        self.sent.came = Some(Came { line, turn, down: Default::default() });
        self.sent.turn = Some(line);
        self.sent.held.set(stays);
        self.sent.up.set(!stays);
        self.sent.at.set(None);
        self.agent_follow = false;
        cx.notify();
    }

    /// Before a frame's new text is laid out: he scrolled to the very end
    /// of the answer to the message sent from here, so it's followed.
    pub(crate) fn follow_from_the_end(&mut self) {
        if self.sent.turn.is_some() && !self.sent.held.get() && !self.sent.up.get() && at_the_end_by_hand(&self.agent_scroll) {
            self.agent_follow = true;
        }
    }

    /// This window's own line (Live, dictation) after the turn that's
    /// held: seen, as he hasn't scrolled away.
    pub(crate) fn follow_own_line(&mut self, cx: &App) {
        if self.sent.held.get() && !self.sent.up.get() && !self.chat.read(cx).agent_streaming {
            self.sent.let_go();
            self.agent_follow = true;
            self.agent_scroll.scroll_to_bottom();
        }
    }

    /// New content came: whether this window follows the end from here.
    pub(crate) fn follows_after_change(&mut self, cx: &App) -> bool {
        if self.sent.turn.is_some() {
            let last = self.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::User(_)));
            if last == self.sent.turn {
                return self.agent_follow || !self.sent.held.get() && !self.sent.up.get() && at_the_end_by_hand(&self.agent_scroll);
            }
            // A turn from elsewhere (the iPhone, Live) came after it.
            self.sent.let_go();
        }
        crate::agent_panel::follow_after_change(self.agent_follow, crate::agent_panel::at_bottom(&self.agent_scroll))
    }

    /// Tab, in the field or on a "Show more": to the next one down, and
    /// from the last to the field again; Shift-Tab the other way. False:
    /// not ours.
    pub(crate) fn tab(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = key.modifiers;
        if key.key != "tab" || m.control || m.alt || m.platform || m.function {
            return false;
        }
        let feet: Vec<(usize, Bounds<Pixels>)> = self.sent.feet.borrow().iter().filter_map(|(&i, a)| Some((i, a.get()?))).collect();
        let field = self.agent_field.focus_handle(cx);
        let chips: Vec<FocusHandle> = crate::new_chat::stops(self, cx).into_iter().map(|i| self.sent.chip_focus(i, cx)).collect();
        let handles: Vec<FocusHandle> = feet.iter().filter_map(|(i, _)| self.sent.focus.borrow().get(i).cloned()).chain(chips).chain([field]).collect();
        let Some(at) = handles.iter().position(|h| h.is_focused(window)) else { return false };
        let n = handles.len();
        if n == 1 {
            return false;
        }
        let to = if m.shift { at + n - 1 } else { at + 1 } % n;
        window.focus(&handles[to], cx);
        crate::new_chat::keys_moved();
        // In view, the nearest way.
        if let Some((_, b)) = feet.get(to) {
            let room = self.agent_scroll.bounds();
            let by = (room.top() - b.top()).max(px(0.)) + (room.bottom() - b.bottom()).min(px(0.));
            if by != px(0.) {
                self.move_chat(by);
            }
        }
        cx.notify();
        true
    }

    /// The chat moved by `by` for something he asked to see: he reads
    /// there, so nothing is held or followed.
    pub(crate) fn move_chat(&mut self, by: Pixels) {
        self.agent_follow = false;
        self.sent.held.set(false);
        self.sent.land();
        self.sent.up.set(true);
        let at = self.agent_scroll.offset();
        self.agent_scroll.set_offset(point(at.x, at.y + by));
        self.agent_pace.stop();
    }

    /// "Show more" or "Show less" of message `i`. Folded, its top is in
    /// view. He's reading it: the end isn't followed.
    pub(crate) fn toggle_prompt(&mut self, i: usize, cx: &mut Context<Self>) {
        self.agent_follow = false;
        self.sent.stay();
        self.sent.up.set(true);
        if !self.sent.open.remove(&i) {
            self.sent.open.insert(i);
        } else if let Some(b) = self.sent.bubble(i).get() {
            let above = self.agent_scroll.bounds().top() - b.top();
            if above > px(0.) {
                let at = self.agent_scroll.offset();
                self.sent.held.set(false);
                self.agent_scroll.set_offset(point(at.x, at.y + above));
                self.agent_pace.stop();
            }
        }
        cx.notify();
    }
}

/// How a message's text is drawn in its bubble.
pub(crate) fn bubble_spec() -> TextSpec {
    TextSpec::body(color::foreground()).compact()
}

/// The bubble's colour as seen: some themes' is a wash over the panel.
pub(crate) fn bubble_fill() -> Hsla {
    color::agent_surface().blend(color::own_message())
}

/// Message `i` in its bubble: `editor`'s text, folded when it's long.
pub(crate) fn body(ws: &Workspace, i: usize, text: &str, editor: Entity<Editor>, cx: &mut Context<Workspace>) -> FoldText {
    let open = ws.sent.open.contains(&i);
    let focus = ws.sent.focus.borrow_mut().entry(i).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
    let place = ws.sent.feet.borrow_mut().entry(i).or_default().clone();
    place.set(None);
    let foot = foot(open)
        .relative()
        .child(crate::tree_drag::measure(&place))
        .id(("agent-prompt-more", i))
        .debug_selector(move || format!("agent-prompt-{}-{i}", if open { "less" } else { "more" }))
        .track_focus(&focus)
        .role(gpui::Role::Button)
        .aria_label(if open { "Show less of your message" } else { "Show more of your message" })
        .aria_expanded(open)
        .cursor_control()
        .hover(|d| d.underline())
        .focus_visible(|d| d.underline())
        .map(|d| crate::agent_click::control(d, cx))
        // Return and Space are clicks too, GPUI's own.
        .on_click(cx.listener(move |ws, _, _, cx| ws.toggle_prompt(i, cx)));
    let ed = editor.read(cx);
    let rests = (!ed.in_use() && !ws.looks_for(i)).then(|| ed.focus.clone());
    FoldText { rests, ..FoldText::new(text, editor.into_any_element(), foot.into_any_element(), open, bubble_fill()) }
}

/// Room for either of its foot's words.
fn foot_w(window: &Window) -> Pixels {
    let spec = TextSpec { size: shape::ui_text(), weight: FontWeight::SEMIBOLD, ..bubble_spec() };
    [MORE, LESS].map(|w| rows_in(&RichText::plain(w), &spec, None, window).1).into_iter().fold(px(0.), Pixels::max)
}

/// "Show more" or "Show less", as drawn.
pub(crate) fn foot(open: bool) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_size(px(shape::ui_text()))
        .line_height(px(FOOT))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color::link())
        .child(if open { LESS } else { MORE })
}

/// A text and its foot, folded or not. How many rows it has is known only
/// once its width is, so it measures its text itself, and lays out what it
/// shows when it's placed: in one frame, whatever the panel's width does.
pub(crate) struct FoldText {
    text: Rc<RichText>,
    spec: Rc<TextSpec>,
    /// The whole text, with a paragraph's margins (`plain_margin`).
    body: AnyElement,
    foot: AnyElement,
    open: bool,
    fill: Hsla,
    /// Its text isn't drawn far out of view (`far_reply`), unless the keys
    /// are in it.
    rests: Option<FocusHandle>,
    far: bool,
}

/// The text at one width it was asked about.
#[derive(Clone, Copy)]
pub(crate) struct Wrapped {
    width: Pixels,
    rows: usize,
}

/// What's drawn: the text's height, and whether it's cut and has a foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    text: f32,
    cut: bool,
    foot: bool,
}

fn shape_of(rows: usize, open: bool, line: f32) -> Shape {
    let long = rows >= FOLDS_FROM;
    let cut = long && !open;
    Shape { text: line * if cut { SHOWN } else { rows } as f32, cut, foot: long }
}

impl Shape {
    fn height(&self, margin: f32) -> f32 {
        self.text + 2. * margin + if self.foot { FOOT_GAP + FOOT + margin } else { 0. }
    }
}

impl FoldText {
    pub fn new(text: &str, body: AnyElement, foot: AnyElement, open: bool, fill: Hsla) -> Self {
        FoldText { text: Rc::new(RichText::plain(text)), spec: Rc::new(bubble_spec()), body, foot, open, fill, rests: None, far: false }
    }
}

impl Element for FoldText {
    type RequestLayoutState = Rc<RefCell<Vec<Wrapped>>>;
    type PrepaintState = Shape;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        let asked: Self::RequestLayoutState = Default::default();
        let (text, spec, open, seen) = (self.text.clone(), self.spec.clone(), self.open, asked.clone());
        let margin = crate::editor::render::plain_margin();
        let id = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let wrap = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let (rows, widest) = rows_in(&text, &spec, wrap, window);
            // At least as wide as its foot, the same open and folded.
            let widest = if rows >= FOLDS_FROM { widest.max(foot_w(window)) } else { widest }.ceil();
            seen.borrow_mut().push(Wrapped { width: wrap.unwrap_or(widest), rows });
            size(known.width.unwrap_or(widest), px(shape_of(rows, open, spec.line_height).height(margin)))
        });
        (id, asked)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, asked: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Shape {
        // Wrapped as its height was worked out: the bounds may be a part
        // of a point off, on the screen's pixels.
        let off = |w: &Wrapped| f32::from(w.width - bounds.size.width).abs();
        let at = asked.borrow().iter().copied().min_by(|a, b| off(a).total_cmp(&off(b)));
        let Wrapped { width, rows } = at.unwrap_or(Wrapped { width: bounds.size.width, rows: 1 });
        let shape = shape_of(rows, self.open, self.spec.line_height);
        let margin = crate::editor::render::plain_margin();
        // (Its room doesn't ask the text drawn: nothing moves without it.)
        self.far = self.rests.as_ref().is_some_and(|keys| !keys.is_focused(window)) && !window.is_a11y_active() && crate::far_reply::far(bounds, window);
        if !self.far {
            self.body.layout_as_root(size(AvailableSpace::Definite(width), AvailableSpace::MinContent), window, cx);
            window.with_content_mask(cut_mask(bounds, &shape), |window| self.body.prepaint_at(bounds.origin, window, cx));
        }
        if shape.foot {
            self.foot.layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MinContent), window, cx);
            self.foot.prepaint_at(bounds.origin + point(px(0.), px(margin + shape.text + FOOT_GAP)), window, cx);
        }
        shape
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut Self::RequestLayoutState, shape: &mut Shape, window: &mut Window, cx: &mut App) {
        if !self.far {
            window.with_content_mask(cut_mask(bounds, shape), |window| self.body.paint(window, cx));
        }
        if shape.cut {
            let end = bounds.top() + px(crate::editor::render::plain_margin() + shape.text);
            let over = Bounds::from_corners(point(bounds.left(), end - px(FADING as f32 * self.spec.line_height)), point(bounds.right() + px(1.), end));
            let clear = crate::design::alpha(self.fill, 0.);
            window.paint_quad(fill(over, linear_gradient(180., linear_color_stop(clear, 0.), linear_color_stop(self.fill, 1.))));
        }
        if shape.foot {
            self.foot.paint(window, cx);
        }
    }
}

/// Cut, only the rows shown are drawn, and take the pointer.
fn cut_mask(bounds: Bounds<Pixels>, shape: &Shape) -> Option<ContentMask<Pixels>> {
    shape.cut.then(|| ContentMask { bounds: Bounds::new(bounds.origin, size(bounds.size.width + px(1.), px(crate::editor::render::plain_margin() + shape.text))) })
}

#[cfg(test)]
#[path = "sent_prompt_tests.rs"]
mod tests;
