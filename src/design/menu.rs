//! Menus: where a button's menu goes ([`hang`]) and the pieces it's built
//! from ([`Popover`], [`MenuItem`], [`MenuSeparator`]), on shadcn's
//! DropdownMenu geometry (`shape::menu_*`).
//!
//! A menu is drawn once, outside any list, with
//! `deferred(anchored().position(pos).anchor(corner).snap_to_window_with_margin(px(EDGE)).child(popover))`,
//! where `(pos, corner)` comes from [`hang`] on the button's measured bounds.

use super::{Pointer, color, icon, menu_w, shadow, shape, text_field};
use gpui::prelude::FluentBuilder;
use gpui::*;

/// A button's menu hangs this far below it (shadcn's `sideOffset`).
pub const SIDE_OFFSET: f32 = 4.;
/// The margin a menu keeps from the window's edges.
pub const EDGE: f32 = 8.;
/// As wide as a menu gets for its longest row.
pub const MAX_W: f32 = 400.;

actions!(menu, [MenuUp, MenuDown, MenuPick, MenuDismiss, MenuLeft, MenuRight]);

/// How long the pointer rests on a row with a submenu before it opens
/// (so moving across to it doesn't open its neighbours'), and on another
/// row before an open one closes.
pub const SUBMENU_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

struct Bound;
impl Global for Bound {}

/// What closes a menu (`Popover::on_dismiss`).
type Dismiss = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// A menu's keys. Bound in its own context, so they win over those of
/// whatever it's drawn in (the editor's arrows, Return and Esc).
pub fn init(cx: &mut App) {
    // Once: bound twice, a key would run twice.
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let c = Some("Menu");
    cx.bind_keys([
        KeyBinding::new("up", MenuUp, c),
        KeyBinding::new("down", MenuDown, c),
        KeyBinding::new("enter", MenuPick, c),
        KeyBinding::new("escape", MenuDismiss, c),
        KeyBinding::new("left", MenuLeft, c),
        KeyBinding::new("right", MenuRight, c),
    ]);
}

/// Where the menu of the button at `b` (window coordinates) goes in a
/// window `viewport` big: `SIDE_OFFSET` below the button with its left
/// edge on the button's left edge; above the button instead when a menu
/// `menu_h` tall doesn't fit below and fits above (or has more room
/// there). Returns the point and the menu corner `anchored` puts on it.
/// Only the button's bounds count, never the pointer, so a click anywhere
/// on the button opens the menu in the same place.
pub fn hang(b: Bounds<Pixels>, menu_h: f32, viewport: Size<Pixels>) -> (Point<Pixels>, Anchor) {
    let below = f32::from(viewport.height - b.bottom()) - SIDE_OFFSET - EDGE;
    let above = f32::from(b.top()) - SIDE_OFFSET - EDGE;
    let up = menu_h > below && (menu_h <= above || above > below);
    if up {
        (point(b.left(), b.top() - px(SIDE_OFFSET)), Anchor::BottomLeft)
    } else {
        (point(b.left(), b.bottom() + px(SIDE_OFFSET)), Anchor::TopLeft)
    }
}

/// The height of a menu of `items` rows and `separators` separators.
pub fn menu_height(items: usize, separators: usize) -> f32 {
    2. * shape::menu_pad() + items as f32 * shape::menu_row_h() + separators as f32 * (SEPARATOR_H + 2. * SEPARATOR_MY)
}

/// A menu's card: the popover ground and shadow, its corners and padding,
/// menu text. `Popover` is built on it, and so are the editor's own lists
/// that keep the keys in the note (the slash menu, the `[[` popup).
pub fn ground<E: Styled>(e: E) -> E {
    e.p(px(shape::menu_pad()))
        .rounded(px(shape::menu_r()))
        .bg(color::popover())
        .shadow(shadow::popover())
        .text_size(px(shape::menu_text()))
        .line_height(px(shape::menu_line()))
        .text_color(color::foreground())
}

/// A menu row's size and corners, and its lit wash when `lit`, for a list
/// drawn on `ground` that isn't a `MenuItem`.
pub fn row_look<E: Styled>(e: E, lit: bool) -> E {
    let e = e.flex_none().h(px(shape::menu_row_h())).px(px(shape::menu_row_px())).flex().items_center().gap(px(shape::menu_gap())).rounded(px(shape::menu_row_r()));
    // The menu's lit row, as MenuItem's (a wash, not a button's fill).
    if lit {
        e.bg(color::accent())
            .text_color(color::accent_foreground())
    } else {
        e
    }
}

const SEPARATOR_H: f32 = 1.;
const SEPARATOR_MY: f32 = 4.;

/// The menu's surface: `popover` ground, radius 10, the popover shadow,
/// 4pt padding all round, a column of rows; as wide as the longest, from
/// 224 to `MAX_W`, and never wider than the window. It occludes what's
/// under it. Styled, interactive and a parent like a `div`, so callers add
/// `on_mouse_down_out`, `track_focus`, `on_key_down` and the rows; a width
/// or anything else they set overrides the defaults.
#[derive(IntoElement)]
pub struct Popover {
    /// Set for a submenu: the menu it hangs from.
    parent: Option<Entity<Keys>>,
    id: ElementId,
    base: Stateful<Div>,
    /// The caller's focus handle for the menu, if it keeps one.
    focus: Option<FocusHandle>,
    /// Where the keys go when it closes, if not where they were.
    back: Option<FocusHandle>,
    dismiss: Option<Dismiss>,
    /// The scrolled list its rows are in.
    scroll: Option<ScrollHandle>,
    /// What's typed in its search field, if it has one.
    query: Option<String>,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Popover {
            id: id.clone(),
            base: ground(div().id(id).occlude().flex().flex_col()),
            focus: None,
            back: None,
            dismiss: None,
            scroll: None,
            query: None,
            parent: None,
        }
    }

    /// The menu's keys go to `handle` (the caller's own); without it, the
    /// menu keeps a handle of its own. Either way it takes the keys as it
    /// opens, and gives them back as it closes.
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// When it closes, the keys go to `back` rather than where they were
    /// as it opened (a caller that moves them first, into a search field
    /// in the menu).
    pub fn keys_back(mut self, back: Option<FocusHandle>) -> Self {
        self.back = back;
        self
    }

    /// A click outside it (and outside its open submenu) or Esc closes it:
    /// `f` does the closing. (Its `&()` lets a caller pass
    /// `cx.listener(|this, _: &(), window, cx| …)`.)
    pub fn on_dismiss(mut self, f: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        let f: Dismiss = std::rc::Rc::new(move |window: &mut Window, cx: &mut App| f(&(), window, cx));
        self.dismiss = Some(f);
        self
    }

    /// Its rows, all of them, are the children of the list `scroll` tracks:
    /// ↑↓ keep the lit one in view.
    pub fn scrolls(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// Its rows are what `query`, typed in a field in it, finds: each time
    /// that changes, the first row that can be picked is the lit one.
    pub fn searched(mut self, query: impl Into<String>) -> Self {
        self.query = Some(query.into());
        self
    }

    /// A submenu of the menu whose keys are `parent`: it takes no keys of
    /// its own; the parent sends it its arrows, Return and typing.
    fn nested(mut self, parent: Entity<Keys>) -> Self {
        self.parent = Some(parent);
        self
    }
}

impl Styled for Popover {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Popover {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for Popover {}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements)
    }
}

/// Keys in a menu, which takes them as it opens: ↑↓ light a row (round
/// at the ends, past the ones that are off), Return picks the lit row as
/// a click would, and typing jumps to the next row whose label starts
/// with what was typed in the last second. Esc runs the caller's
/// `on_dismiss`, or goes on to the caller if it has none. While a field
/// in the menu has the keys, typing is the field's; ↑↓, Return and Esc
/// are still the menu's.
#[derive(Default)]
pub(crate) struct Keys {
    /// The menu's own focus handle, for callers that keep none.
    own: Option<FocusHandle>,
    /// It has been drawn: the keys were taken.
    opened: bool,
    /// This frame's rows, in order, as they're drawn.
    rows: Vec<Row>,
    lit: Option<usize>,
    typed: String,
    typed_at: Option<std::time::Instant>,
    /// The row whose submenu is open.
    sub: Option<usize>,
    /// That row's label: rows can come in above it while it's open.
    sub_name: SharedString,
    /// Another row was drawn in its place, and whether it was lit: it's
    /// looked for further down.
    strayed: Option<bool>,
    /// The open submenu's keys.
    sub_keys: Option<Entity<Keys>>,
    /// Where the open submenu was drawn (a press there isn't outside).
    sub_bounds: Option<Bounds<Pixels>>,
    /// Where each row with a submenu was last drawn, to hang it beside.
    sub_rows: std::collections::HashMap<usize, Bounds<Pixels>>,
    /// Opened by →, or searched: light its first row as it's drawn.
    light_first: bool,
    /// The search its rows were last drawn for.
    query: Option<String>,
    /// The submenu was just opened: it starts with nothing lit.
    fresh: bool,
    /// The scrolled list its rows are in (`Popover::scrolls`).
    scroll: Option<ScrollHandle>,
}

struct Row {
    label: SharedString,
    on: Option<std::rc::Rc<ClickHandler>>,
    /// It opens a submenu.
    sub: bool,
}

impl Keys {
    /// The lit row, scrolled into view.
    fn show_lit(&self) {
        if let (Some(s), Some(i)) = (&self.scroll, self.lit) {
            s.scroll_to_item(i);
        }
    }

    /// The next row that can be picked from `from`, `step` (±1) at a time, round.
    fn step(&self, from: Option<usize>, step: isize) -> Option<usize> {
        let n = self.rows.len() as isize;
        if n == 0 {
            return None;
        }
        let start = match from {
            Some(i) => i as isize,
            None if step > 0 => -1,
            None => n,
        };
        (1..=n).map(|k| (start + step * k).rem_euclid(n) as usize).find(|&i| self.rows[i].on.is_some() || self.rows[i].sub)
    }

    /// The row of the open submenu is still there.
    fn sub_shown(&self) -> bool {
        self.sub.and_then(|i| self.rows.get(i)).is_some_and(|r| r.sub && r.label == self.sub_name)
    }

    fn open_sub(&mut self, i: usize) {
        self.sub = Some(i);
        self.sub_name = self.rows.get(i).map(|r| r.label.clone()).unwrap_or_default();
    }

    /// Row `i` is drawn, called `label`: an open submenu goes along with its
    /// own row, and closes if that's gone. True if it moved here.
    fn follow_sub(&mut self, i: usize, label: &SharedString, has_sub: bool) -> bool {
        if self.sub == Some(i) && (*label != self.sub_name || !has_sub) {
            self.sub = None;
            self.strayed = Some(self.lit == Some(i));
            if self.lit == Some(i) {
                self.lit = None;
            }
            return false;
        }
        if !has_sub || *label != self.sub_name {
            return false;
        }
        let Some(lit) = self.strayed.take() else { return false };
        if lit {
            self.lit = Some(i);
        }
        self.sub = Some(i);
        // Near enough until it's measured there.
        if let Some(b) = i.checked_sub(1).and_then(|was| self.sub_rows.get(&was).copied()) {
            self.sub_rows.entry(i).or_insert(b);
        }
        true
    }

    fn close_sub(&mut self) -> bool {
        let was = self.sub.take().is_some();
        self.sub_keys = None;
        self.sub_bounds = None;
        was
    }

    /// `ch` typed at `now` (the app's clock): the next row (from the lit
    /// one) whose label starts with what's been typed in the last second.
    fn jump(&mut self, ch: &str, now: std::time::Instant) {
        if self.typed_at.is_none_or(|t| now.duration_since(t) > std::time::Duration::from_secs(1)) {
            self.typed.clear();
        }
        self.typed_at = Some(now);
        self.typed.push_str(&ch.to_lowercase());
        let n = self.rows.len();
        // A new first letter looks past the lit row; more letters may stay on it.
        let first = if self.typed.chars().count() == 1 { 1 } else { 0 };
        let from = self.lit.unwrap_or(n.saturating_sub(1));
        let typed = self.typed.clone();
        self.lit = (first..n + first)
            .map(|k| (from + k) % n.max(1))
            .find(|&i| self.rows.get(i).is_some_and(|r| (r.on.is_some() || r.sub) && r.label.to_lowercase().starts_with(&typed)))
            .or(self.lit);
    }
}

thread_local! {
    /// The menu being drawn: its rows add themselves as they're drawn,
    /// which is right after the popover itself.
    static DRAWING: std::cell::RefCell<Option<Entity<Keys>>> = const { std::cell::RefCell::new(None) };
}

/// Drawn last in a submenu: the rows drawn from here on are `0`'s.
#[derive(IntoElement)]
struct RowsOf(Entity<Keys>);

impl RenderOnce for RowsOf {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        DRAWING.with(|d| *d.borrow_mut() = Some(self.0));
        div().absolute().size_0()
    }
}

impl RenderOnce for Popover {
    /// It fades in as it opens.
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.base.style().size.width.is_none() {
            let most = (window.viewport_size().width - px(2. * EDGE)).min(px(MAX_W));
            self.base = self.base.min_w(px(menu_w::SM).min(most)).max_w(most);
        }
        let keys = window.use_keyed_state(self.id.clone(), cx, |_, cx| Keys { own: Some(cx.focus_handle()), ..Keys::default() });
        super::tooltip::quiet(&self.id, window, cx);
        keys.update(cx, |k, _| {
            k.rows.clear();
            k.strayed = None;
            k.scroll = self.scroll.clone();
        });
        DRAWING.with(|d| *d.borrow_mut() = Some(keys.clone()));
        // A submenu: its parent has the keys and sends them on.
        if let Some(parent) = &self.parent {
            let me = keys.clone();
            // Opened by →: its first row is lit, as it's drawn.
            let (fresh, first) = parent.update(cx, |k, _| {
                k.sub_keys = Some(me);
                (std::mem::take(&mut k.fresh), std::mem::take(&mut k.light_first))
            });
            if fresh {
                keys.update(cx, |k, _| {
                    k.lit = None;
                    k.light_first = first;
                    k.close_sub();
                });
            }
            let record = parent.clone();
            let measure = canvas(
                move |b, _, cx| record.update(cx, |k, _| k.sub_bounds = Some(b)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();
            // The rows after the one it hangs from are the parent's again.
            return super::motion::fade_in(self.base.child(measure).child(RowsOf(parent.clone())), self.id);
        }
        let handle = self.focus.clone().or_else(|| keys.read(cx).own.clone()).expect("a menu's focus handle");
        if !keys.read(cx).opened {
            take_keys(&keys, &handle, self.back.clone(), window, cx);
        }
        // Another search, other rows: none of the old ones stays lit.
        if self.query.is_some() && keys.read(cx).query != self.query {
            let typed = keys.update(cx, |k, _| {
                let typed = std::mem::replace(&mut k.query, self.query.take()).is_some();
                if typed {
                    k.lit = None;
                    k.light_first = true;
                }
                typed
            });
            if let Some(s) = self.scroll.as_ref().filter(|_| typed) {
                s.scroll_to_item(0);
            }
        }
        let dismiss = self.dismiss.clone();
        let (k1, k2, k3, k4, k5, k6, k7, k8) =
            (keys.clone(), keys.clone(), keys.clone(), keys.clone(), keys.clone(), keys.clone(), keys.clone(), keys.clone());
        let out = dismiss.clone();
        let (own, own_esc) = (handle.clone(), handle.clone());
        let base = self
            .base
            .track_focus(&handle)
            .key_context("Menu")
            // The keys are in a field in it: these are the menu's all the same.
            .capture_action(from_field::<text_field::Down>(handle.clone(), MenuDown))
            .capture_action(from_field::<text_field::Up>(handle.clone(), MenuUp))
            .capture_action(from_field::<text_field::Submit>(handle.clone(), MenuPick))
            .capture_action(move |_: &text_field::Cancel, window, cx| {
                if own_esc.is_focused(window) {
                    return;
                }
                cx.stop_propagation();
                // Closing gives the keys back only if the menu itself had
                // them (`take_keys`).
                window.focus(&own_esc, cx);
                window.dispatch_action(Box::new(MenuDismiss), cx);
            })
            // A press outside closes it, unless it's in its open submenu.
            .when_some(out, |d, out| {
                d.on_mouse_down_out(move |ev: &MouseDownEvent, window, cx| {
                    if chain(&k8, cx).iter().any(|k| k.read(cx).sub_shown() && k.read(cx).sub_bounds.is_some_and(|b| b.contains(&ev.position))) {
                        return;
                    }
                    out(window, cx)
                })
            })
            .on_action(move |_: &MenuDown, window, cx| {
                let a = chain(&k1, cx).pop().expect("one");
                a.update(cx, |k, _| k.lit = k.step(k.lit, 1));
                a.read(cx).show_lit();
                window.refresh();
            })
            .on_action(move |_: &MenuUp, window, cx| {
                let a = chain(&k2, cx).pop().expect("one");
                a.update(cx, |k, _| k.lit = k.step(k.lit, -1));
                a.read(cx).show_lit();
                window.refresh();
            })
            .on_action(move |_: &MenuPick, window, cx| {
                let a = chain(&k3, cx).pop().expect("one");
                // Return on a row with a submenu opens it, as → does.
                if open_lit_sub(&a, cx) {
                    window.refresh();
                    return;
                }
                let pick = a.read(cx).lit.and_then(|i| a.read(cx).rows.get(i).and_then(|r| r.on.clone()));
                let Some(pick) = pick else {
                    cx.propagate();
                    return;
                };
                pick(&ClickEvent::Keyboard(KeyboardClickEvent { button: KeyboardButton::Enter, bounds: Bounds::default() }), window, cx);
                window.refresh();
            })
            .on_action(move |_: &MenuRight, window, cx| {
                let a = chain(&k5, cx).pop().expect("one");
                if open_lit_sub(&a, cx) {
                    window.refresh();
                } else {
                    cx.propagate();
                }
            })
            .on_action(move |_: &MenuLeft, window, cx| {
                // ← closes only the submenu.
                if close_deepest(&k6, cx) {
                    window.refresh();
                } else {
                    cx.propagate();
                }
            })
            .on_action(move |_: &MenuDismiss, window, cx| {
                // Esc closes only the submenu, if one is open.
                if close_deepest(&k7, cx) {
                    window.refresh();
                    return;
                }
                match &dismiss {
                    Some(f) => {
                        f(window, cx);
                        window.refresh();
                    }
                    None => cx.propagate(),
                }
            })
            .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                // Typed in a field in the menu: the field's.
                if !own.is_focused(window) {
                    return;
                }
                let m = &ev.keystroke.modifiers;
                if m.platform || m.control || m.function || m.alt {
                    return;
                }
                match ev.keystroke.key_char.as_deref() {
                    Some(ch) if !ch.is_empty() && ch.chars().all(|c| c.is_alphanumeric() || c == ' ') => {
                        let a = chain(&k4, cx).pop().expect("one");
                        let now = cx.background_executor().now();
                        a.update(cx, |k, _| k.jump(ch, now));
                        a.read(cx).show_lit();
                        cx.stop_propagation();
                        window.refresh();
                    }
                    _ => {}
                }
            });
        super::motion::fade_in(base, self.id)
    }
}

/// A key pressed in a field in the menu whose handle is `own` is the menu's
/// `to`. With the keys in the menu itself (a field's own menu, drawn in the
/// field), it isn't touched.
fn from_field<A: Action>(own: FocusHandle, to: impl Action) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    move |_: &A, window: &mut Window, cx: &mut App| {
        if own.is_focused(window) {
            return;
        }
        cx.stop_propagation();
        window.dispatch_action(to.boxed_clone(), cx);
    }
}

/// The menu and its open submenus, outermost first: the keys go to the
/// last one.
fn chain(root: &Entity<Keys>, cx: &App) -> Vec<Entity<Keys>> {
    let mut out = vec![root.clone()];
    while out.len() < 8 {
        let k = out.last().expect("one").read(cx);
        match &k.sub_keys {
            Some(next) if k.sub_shown() => {
                let next = next.clone();
                out.push(next);
            }
            _ => break,
        }
    }
    out
}

/// ← or Esc: the deepest open submenu closes. True if there was one.
fn close_deepest(root: &Entity<Keys>, cx: &mut App) -> bool {
    let c = chain(root, cx);
    match c.len() {
        0 | 1 => false,
        n => c[n - 2].update(cx, |k, _| k.close_sub()),
    }
}

/// The lit row of the menu `keys` opens its submenu, its first row lit:
/// true if it has one.
fn open_lit_sub(keys: &Entity<Keys>, cx: &mut App) -> bool {
    keys.update(cx, |k, _| match k.lit {
        Some(i) if k.rows.get(i).is_some_and(|r| r.sub) => {
            k.open_sub(i);
            k.fresh = true;
            k.light_first = true;
            true
        }
        _ => false,
    })
}

/// Gives a closed menu's keys back: one per window, while its menu is
/// open (a new menu in the window replaces it).
struct Giver;

thread_local! {
    static GIVERS: std::cell::RefCell<Vec<(WindowId, Entity<Giver>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A menu opening takes the keys, once it's on screen (a field in it that
/// has them already keeps them), and gives them back where they were, or
/// to `back`, when it's gone: when the window's focus is lost with it.
fn take_keys(keys: &Entity<Keys>, handle: &FocusHandle, back: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    keys.update(cx, |k, _| k.opened = true);
    let back = back.or_else(|| window.focused(cx)).filter(|b| b != handle);
    let win = window.window_handle().window_id();
    let giver = cx.new(|_| Giver);
    let menu = handle.clone();
    giver
        .update(cx, |_, cx| {
            cx.on_focus_lost(window, move |_, window, cx| {
                // Lost with the menu: the focus still names it, but it's
                // no longer drawn. Anything else lost isn't ours.
                if !menu.is_focused(window) {
                    return;
                }
                if let Some(b) = &back {
                    window.focus(b, cx);
                    // This is told while a frame is drawn, where a focus asks
                    // for no other: without one, what shows only with the
                    // keys (the note's format bar) waits for the next change.
                    window.defer(cx, |window, _| window.refresh());
                }
                // Done: dropped, so the listener goes too.
                GIVERS.with(|g| g.borrow_mut().retain(|(w, _)| *w != win));
            })
        })
        .detach();
    GIVERS.with(|g| {
        let mut g = g.borrow_mut();
        g.retain(|(w, _)| *w != win);
        g.push((win, giver));
    });
    let menu = handle.clone();
    window.defer(cx, move |window, cx| {
        if !menu.contains_focused(window, cx) {
            window.focus(&menu, cx);
        }
    });
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// One row of a menu: 32 high, 4pt in from the popover's padding, 8pt
/// side padding, radius 8; an optional 16pt icon, 8pt, then the label.
/// Hover lights it with `accent`. `.destructive(true)` draws it in
/// `destructive` with a `destructive_soft` hover; `.disabled(true)` draws
/// it at 50% and drops its click.
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    icon: Option<&'static str>,
    label: SharedString,
    /// Muted text on the right: a shortcut, or why it's off.
    hint: Option<SharedString>,
    /// A second line under the label, with its marked parts.
    detail: Option<(SharedString, Vec<std::ops::Range<usize>>)>,
    destructive: bool,
    disabled: bool,
    /// A tick before it: `Some(on)` keeps the tick's room.
    checked: Option<bool>,
    /// The one of a list that's open now: the sidebar's selected look.
    selected: bool,
    on_click: Option<ClickHandler>,
    /// Its submenu's rows (a `▸` row).
    submenu: Option<Vec<AnyElement>>,
    /// They scroll when they're taller than the window.
    submenu_scrolls: bool,
    /// Small muted words right after the label, cut with "…".
    beside: Option<SharedString>,
    /// Steps in from the left (a path's levels).
    indent: usize,
}

/// The hover group a row's icon follows, so it changes colour with the label.
const ITEM_GROUP: &str = "menu-item";

#[cfg(test)]
thread_local! {
    static HINTS: std::cell::RefCell<std::collections::HashMap<String, Option<String>>> = Default::default();
}

/// The hint the row `id` was drawn with last (`Some(None)`: drawn with
/// none), for the tests.
#[cfg(test)]
pub fn hint_shown(id: &str) -> Option<Option<String>> {
    HINTS.with(|h| h.borrow().get(id).cloned())
}

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        MenuItem {
            id: id.into(),
            icon: None,
            label: label.into(),
            hint: None,
            detail: None,
            destructive: false,
            disabled: false,
            checked: None,
            selected: false,
            on_click: None,
            submenu: None,
            submenu_scrolls: false,
            beside: None,
            indent: 0,
        }
    }
    /// The row `steps` steps further in (12pt each): a level of a path.
    pub fn indent(mut self, steps: usize) -> Self {
        self.indent = steps;
        self
    }
    /// A row that opens a submenu of `rows` beside it: on →, Return, a
    /// click, or the pointer resting on it (`SUBMENU_DELAY`). The parent
    /// keeps the keys and sends them on; ← or Esc closes just the submenu.
    pub fn submenu(mut self, rows: impl IntoIterator<Item = AnyElement>) -> Self {
        self.submenu = Some(rows.into_iter().collect());
        self
    }
    /// `submenu`, for a list that can be long: it scrolls when it's taller
    /// than the window. Each of `rows` is one row (no separators).
    pub fn long_submenu(mut self, rows: impl IntoIterator<Item = AnyElement>) -> Self {
        self.submenu_scrolls = true;
        self.submenu(rows)
    }
    /// Small muted words right after the label, which stays whole; they're
    /// cut with "…" when there's no room.
    pub fn beside(mut self, words: Option<SharedString>) -> Self {
        self.beside = words;
        self
    }
    /// A 16pt icon before the label (a file in `assets/icons/`), in the label's colour.
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Muted text after the label, on the right ("\u{2318},", "Coming soon").
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }
    /// A second, muted line under the label; without one, a row like any
    /// other.
    pub fn detail(mut self, line: Option<(SharedString, Vec<std::ops::Range<usize>>)>) -> Self {
        self.detail = line;
        self
    }

    /// The row's shortcut as its hint, read from the bindings
    /// (`shortcuts::key_of`); nothing bound, no hint.
    pub fn key(mut self, key: Option<SharedString>) -> Self {
        self.hint = key;
        self
    }
    pub fn destructive(mut self, on: bool) -> Self {
        self.destructive = on;
        self
    }
    #[cfg(test)]
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }
    #[cfg(test)]
    pub fn hint_text(&self) -> Option<String> {
        self.hint.as_ref().map(|h| h.to_string())
    }

    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// A tick before the row when `on` (the room is kept when off, so
    /// the rows of a ticked list line up).
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    /// The row of what's open now, highlighted as the sidebar highlights
    /// the open note. As there, the pointer doesn't change it, and with
    /// the keys on it, it has a ring.
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

/// A row's fill and text while it's `selected` (the sidebar's, whether
/// lit or not) or `lit`; neither, none.
fn row_wash(selected: bool, lit: bool, danger: bool) -> Option<(Hsla, Hsla)> {
    match (selected, lit) {
        (true, _) => Some((color::menu_selected(), color::sidebar_text_on())),
        (false, true) if danger => Some((color::destructive_soft(), color::destructive())),
        (false, true) => Some((color::accent(), color::accent_foreground())),
        (false, false) => None,
    }
}

impl RenderOnce for MenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (danger, off) = (self.destructive, self.disabled);
        let selected = self.selected;
        let on_click = self.on_click.filter(|_| !off).map(std::rc::Rc::new);
        let has_sub = self.submenu.is_some() && !off;
        // Into the menu's rows, for its keys. One row is lit, by the keys
        // or the mouse alike: the pointer on a row makes it the lit one.
        let slot = DRAWING.with(|d| {
            let keys = d.borrow().clone()?;
            let (i, lit) = keys.update(cx, |k, _| {
                k.rows.push(Row { label: self.label.clone(), on: on_click.clone(), sub: has_sub });
                let i = k.rows.len() - 1;
                if k.follow_sub(i, &self.label, has_sub) {
                    // Beside its row, once that's measured.
                    window.on_next_frame(|window, _| window.refresh());
                }
                // A submenu opened by →, or a new search, lights the first
                // row that can be picked.
                if k.light_first && k.lit.is_none() && (on_click.is_some() || has_sub) {
                    k.lit = Some(i);
                    k.light_first = false;
                }
                // Its row stays lit while its submenu is open.
                (i, k.lit == Some(i) || k.sub == Some(i))
            });
            Some((keys, i, lit))
        });
        let lit = slot.as_ref().is_some_and(|s| s.2);
        // The open submenu, beside this row (to its left when there's no
        // room on the right), inside the window.
        let sub_open = slot.as_ref().filter(|_| has_sub).and_then(|(keys, i, _)| {
            let k = keys.read(cx);
            (k.sub == Some(*i)).then(|| (keys.clone(), k.sub_rows.get(i).copied()))
        });
        let submenu = match (sub_open, self.submenu) {
            (Some((keys, row)), Some(rows)) => {
                let w = window.viewport_size().width;
                let (at, corner) = match row {
                    Some(r) if r.right() + keys.read(cx).sub_bounds.map_or(px(menu_w::SM), |b| b.size.width) + px(EDGE) > w => (point(r.left() - px(shape::menu_pad()), r.top() - px(shape::menu_pad())), Anchor::TopRight),
                    Some(r) => (point(r.right() + px(shape::menu_pad()), r.top() - px(shape::menu_pad())), Anchor::TopLeft),
                    None => (point(px(0.), px(0.)), Anchor::TopLeft),
                };
                let id: SharedString = format!("{}-submenu", self.id).into();
                let pop = Popover::new(ElementId::Name(id.clone())).nested(keys);
                let pop = if self.submenu_scrolls {
                    // Kept while it's open: opened again, it's at its top.
                    let scroll = window.use_keyed_state(ElementId::Name(format!("{id}-scroll").into()), cx, |_, _| ScrollHandle::new()).read(cx).clone();
                    let tallest = window.viewport_size().height - px(2. * (EDGE + shape::menu_pad()));
                    pop.scrolls(&scroll)
                        .child(super::scroll::vertical(div().id(ElementId::Name(format!("{id}-rows").into()))).track_scroll(&scroll).max_h(tallest).flex().flex_col().children(rows))
                        .child(super::scroll::bar(ElementId::Name(format!("{id}-bar").into()), scroll).always())
                } else {
                    pop.children(rows)
                };
                let pop = pop.debug_selector(move || id.to_string());
                Some(deferred(anchored().position(at).anchor(corner).snap_to_window_with_margin(px(EDGE)).child(pop)).with_priority(3))
            }
            _ => None,
        };
        // Where a row with a submenu is, to hang it beside.
        let measure = slot.as_ref().filter(|_| has_sub).map(|(keys, i, _)| {
            let (keys, i) = (keys.clone(), *i);
            canvas(
                move |b, _, cx| {
                    keys.update(cx, |k, _| {
                        k.sub_rows.insert(i, b);
                    })
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        });
        let fg = if danger { color::destructive() } else { color::foreground() };
        let lit_fg = if danger { color::destructive() } else { color::accent_foreground() };
        let fill = if danger { color::destructive_soft() } else { color::accent() };
        // Tests find a row by its id.
        let selector = self.id.to_string();
        let selector_lit = format!("{selector}-lit");
        let selector_checked = format!("{selector}-checked");
        let selector_selected = format!("{selector}-selected");
        let selector_ring = format!("{selector}-ring");
        let selector_label = format!("{selector}-label");
        let selector_detail = format!("{selector}-detail");
        let selector_hint = format!("{selector}-hint");
        let selector_beside = format!("{selector}-beside");
        #[cfg(test)]
        HINTS.with(|h| h.borrow_mut().insert(selector.clone(), self.hint.as_ref().map(|h| h.to_string())));
        div()
            .id(self.id)
            .debug_selector(move || selector)
            .group(ITEM_GROUP)
            .flex_none()
            .map(|d| if self.detail.is_some() { d.py(px(4.)).items_start() } else { d.h(px(shape::menu_row_h())).items_center() })
            .mx(px(shape::menu_pad()))
            .px(px(shape::menu_row_px()))
            .when(self.indent > 0, |d| d.pl(px(shape::menu_row_px() + 12. * self.indent as f32)))
            .flex()
            .gap(px(shape::menu_gap()))
            .rounded(px(shape::menu_row_r()))
            .text_size(px(shape::menu_text()))
            .line_height(px(shape::menu_line()))
            .text_color(fg)
            .when(off, |d| d.opacity(0.5))
            .when(!off, |d| d.cursor_control())
            .map(|d| match slot.clone() {
                // In a menu: lit is the menu's one lit row.
                Some((keys, i, _)) if !off => d.on_hover(move |over: &bool, window, cx| {
                    let by_keys = window.last_input_was_keyboard();
                    let changed = keys.update(cx, |k, _| {
                        let was = k.lit;
                        if *over {
                            k.lit = Some(i);
                        // A key ends the hover of a pointer at rest: with a
                        // search field, its row stays lit for that key (an
                        // arrow, Return), which comes only after this.
                        } else if k.lit == Some(i) && !(by_keys && k.query.is_some()) {
                            k.lit = None;
                        }
                        was != k.lit
                    });
                    if changed {
                        window.refresh();
                    }
                    // Resting on a row: after a moment, its submenu opens,
                    // or another row's open one closes.
                    let open = keys.read(cx).sub;
                    if *over && (has_sub || open.is_some_and(|s| s != i)) {
                        let keys = keys.clone();
                        window
                            .spawn(cx, async move |cx| {
                                cx.background_executor().timer(SUBMENU_DELAY).await;
                                let _ = cx.update(|window, cx| {
                                    let changed = keys.update(cx, |k, _| {
                                        if k.lit != Some(i) {
                                            return false;
                                        }
                                        if has_sub {
                                            if k.sub == Some(i) {
                                                return false;
                                            }
                                            k.close_sub();
                                            k.open_sub(i);
                                            k.fresh = true;
                                            true
                                        } else {
                                            k.close_sub()
                                        }
                                    });
                                    if changed {
                                        window.refresh();
                                    }
                                });
                            })
                            .detach();
                    }
                }),
                Some(_) => d,
                // Drawn on its own: the plain hover.
                None if !off => d.hover(move |s| s.bg(fill).text_color(lit_fg)),
                None => d,
            })
            .when_some(row_wash(selected, lit, danger), |d, (bg, ink)| d.bg(bg).text_color(ink))
            .when(selected && lit && window.last_input_was_keyboard(), |d| {
                d.relative().child(div().debug_selector(move || selector_ring).absolute().inset_0().rounded(px(shape::menu_row_r())).border_2().border_color(color::ring()))
            })
            .when_some(self.checked, |d, on| {
                d.child(
                    div()
                        .flex_none()
                        // As wide as an icon: the words of both are in line.
                        .w(px(16.))
                        .flex()
                        .justify_center()
                        .when(on, |s| s.debug_selector(move || selector_checked).child(icon("check", 14., if lit { lit_fg } else { fg }))),
                )
            })
            .when_some(self.icon, |d, name| {
                d.child(
                    icon(name, 16., if lit { lit_fg } else { fg })
                        .when(!off && !lit, |s| s.group_hover(ITEM_GROUP, move |s| s.text_color(lit_fg))),
                )
            })
            .child(
                div()
                    .debug_selector(move || selector_label)
                    .map(|d| if self.beside.is_some() { d.flex_none() } else { d.flex_1().min_w_0() })
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(self.label)
                    .children(self.detail.map(|(text, marks)| {
                        div()
                            .debug_selector(move || selector_detail)
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(shape::ui_small()))
                            .text_color(color::muted_foreground())
                            .child(crate::chat_search::piece_line(text, marks))
                    })),
            )
            .when_some(self.beside, |d, words| {
                d.child(
                    div()
                        .debug_selector(move || selector_beside)
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(shape::ui_small()))
                        .text_color(color::muted_foreground())
                        .child(words),
                )
            })
            .when_some(self.hint, |d, h| d.child(div().debug_selector(move || selector_hint).flex_none().text_color(color::muted_foreground()).child(h)))
            .when(has_sub, |d| d.child(icon("chevron-right", 14., if lit { lit_fg } else { color::muted_foreground() })))
            .when_some(on_click, |d, f| d.on_click(move |ev, window, cx| f(ev, window, cx)))
            // A click on a row with a submenu opens it at once.
            .when_some(slot.as_ref().filter(|_| has_sub && !off).map(|(k, i, _)| (k.clone(), *i)), |d, (keys, i)| {
                d.on_click(move |_, window, cx| {
                    keys.update(cx, |k, _| {
                        k.lit = Some(i);
                        if k.sub != Some(i) {
                            k.close_sub();
                            k.open_sub(i);
                            k.fresh = true;
                        }
                    });
                    window.refresh();
                })
            })
            // Tests see which row is selected, and which is lit.
            .when(selected, |d| d.child(div().absolute().size_0().debug_selector(move || selector_selected)))
            .when(lit, |d| d.child(div().absolute().size_0().debug_selector({
                let s = selector_lit.clone();
                move || s.clone()
            })))
            .children(measure)
            .children(submenu)
    }
}

/// A 1pt rule between groups of rows, 4pt above and below, inset to the
/// rows' content: 12 from the popover's edges (its 4pt padding + 8).
#[derive(IntoElement, Default)]
pub struct MenuSeparator;

impl MenuSeparator {
    pub fn new() -> Self {
        MenuSeparator
    }
}

impl RenderOnce for MenuSeparator {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex_none()
            .h(px(SEPARATOR_H))
            .my(px(SEPARATOR_MY))
            .mx(px(shape::rule_inset() - shape::menu_pad()))
            .bg(color::border())
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod key_tests;

#[cfg(test)]
#[path = "menu_width_tests.rs"]
mod width_tests;

#[cfg(test)]
#[path = "submenu_tests.rs"]
mod submenu_tests;

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings in `gpui::test`, which shadows `#[test]`.
    use super::{color, hang, menu_height, row_wash};
    use gpui::{Anchor, Bounds, Pixels, Size, point, px, size};

    fn button(top: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(top)), size(px(22.), px(22.)))
    }
    const WINDOW: Size<Pixels> = Size { width: px(1200.), height: px(800.) };

    #[test]
    fn hangs_below_left_aligned_when_it_fits() {
        let (pos, corner) = hang(button(100.), 240., WINDOW);
        assert_eq!(corner, Anchor::TopLeft);
        assert_eq!(pos, point(px(100.), px(126.)), "4pt under the button's bottom (122)");
    }

    #[test]
    fn flips_above_near_the_bottom() {
        let (pos, corner) = hang(button(700.), 240., WINDOW);
        assert_eq!(corner, Anchor::BottomLeft);
        assert_eq!(pos, point(px(100.), px(696.)), "4pt above the button's top");
    }

    #[test]
    fn stays_below_when_neither_side_fits_but_below_is_bigger() {
        let small = Size { width: px(1200.), height: px(300.) };
        let (_, corner) = hang(button(60.), 400., small);
        assert_eq!(corner, Anchor::TopLeft);
    }

    #[test]
    fn a_selected_row_has_the_sidebars_colours_lit_or_not() {
        let _look = crate::design::theme_tests::hold_look();
        let was = crate::theme::dark();
        for dark in [false, true] {
            crate::theme::set_dark(dark);
            let sidebar = Some((color::menu_selected(), color::sidebar_text_on()));
            assert_eq!((row_wash(true, false, false), row_wash(true, true, false)), (sidebar, sidebar));
            assert_eq!(row_wash(false, true, false), Some((color::accent(), color::accent_foreground())));
            assert_eq!(row_wash(false, false, false), None);
        }
        crate::theme::set_dark(was);
    }

    #[test]
    fn height_counts_padding_rows_and_separators() {
        assert_eq!(menu_height(7, 1), 4. * 2. + 7. * 32. + 9.);
    }
}
