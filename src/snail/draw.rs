//! The snail on the message box: its shapes, exactly as on the owner's page,
//! and the element that draws it.
//!
//! **It's drawn only while something moves**: frames are asked for during a
//! movement (60 a second at most, 30 while it only thinks or reads), and between two a single timer waits.
//! At rest there's neither. It takes no clicks: it's only painted.

use super::moves::{Around, BITES, HIDDEN, MARGIN, Next, P, Pose, SIDE, Snail, Still, right_end};
use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::design::{color, motion};
use crate::tree_drag::Area;
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

// ---- what's around it ----

/// Its place on the page: `Around` from the app, and what's only known once
/// all is laid out.
struct Track {
    snail: Snail,
    /// The snail's clock starts here.
    zero: Instant,
    /// The timer that waits for the next movement.
    due: Option<Instant>,
    /// From when on a frame is waited for (`frame`).
    frame: Option<Instant>,
    /// Reduce Motion: the pose, the one it fades from, since when.
    still: Option<(Option<Still>, Option<Still>, f64)>,
    /// Whether the pill was told that it's there.
    shown: bool,
}

thread_local! {
    /// Each window's own, by its message field.
    static TRACKS: RefCell<HashMap<EntityId, Track>> = RefCell::new(HashMap::new());
    /// Where the transcript's text ends, the row "What the assistant did"
    /// and its words.
    static END: Area = Area::default();
    static ROW: Area = Area::default();
    static WORDS: Area = Area::default();
}

#[cfg(test)]
thread_local! {
    /// The frames and the timers asked for so far.
    pub(crate) static ASKED: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    /// How many wait for a frame right now.
    static WAITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn measured(area: &'static std::thread::LocalKey<Area>) -> Option<AnyElement> {
    super::on().then(|| area.with(|a| crate::tree_drag::measure(a).into_any_element()))
}

/// Put last in the transcript: where its text ends.
pub(crate) fn measure_end() -> Option<AnyElement> {
    measured(&END).map(|m| div().relative().h(px(0.)).child(m).into_any_element())
}

pub(crate) fn measure_row() -> Option<AnyElement> {
    measured(&ROW)
}

pub(crate) fn measure_words() -> Option<AnyElement> {
    measured(&WORDS)
}

/// `field`, here and below: the window's message field.
pub(crate) fn shown(field: EntityId) -> bool {
    TRACKS.with_borrow(|t| t.get(&field).is_some_and(|t| t.shown))
}

/// The panel is closed: the snail comes again when it opens.
pub(crate) fn away(field: EntityId) {
    TRACKS.with_borrow_mut(|t| t.remove(&field));
}

/// How much the answer has said so far.
fn words(log: &[Line]) -> usize {
    log.iter().rev().take_while(|l| !matches!(l, Line::User(_))).map(|l| if let Line::Assistant(t) = l { t.len() } else { 0 }).sum()
}

/// Below the text field, over the row above it: the widest gap between the
/// row's words and the shell.
const GAP: f32 = 8.;
/// Under the row (`ai_activity`), and the box's side margin (`agent_panel`).
const UNDER_ROW: f32 = 8.;
const BOX_SIDE: f32 = 12.;

/// Whether the snail's place above `edge` is taken, and the furthest left
/// it may stand, from the panel's left. `room`: the transcript's bottom;
/// `end`: its text's; `row`: the row and its words, if it's there, closed.
pub(super) fn place(edge: f32, room: f32, end: Option<f32>, row: Option<(Bounds<Pixels>, Bounds<Pixels>)>, panel: f32) -> (bool, f64) {
    // The row right above the box is let be; anything else takes the place.
    let row = row.filter(|(r, _)| (f32::from(r.bottom()) + UNDER_ROW - edge).abs() < 1.5);
    let high = row.map_or(0., |(r, _)| f32::from(r.size.height) + UNDER_ROW);
    let taken = edge - room > high + 1.5 || end.is_some_and(|e| e > edge - SIDE as f32);
    (taken, row.map_or(MARGIN, |(_, w)| f64::from(f32::from(w.right()) + GAP - panel).max(MARGIN)))
}

/// The snail on the message box's top edge: put last in the box.
pub(crate) fn on_edge(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if !super::on() {
        return None;
    }
    let chat = ws.chat.read(cx);
    let around = Around {
        ai: super::act_now(chat),
        well: super::went_well(&chat.agent_log),
        words: words(&chat.agent_log),
        ..Default::default()
    };
    let scroll = ws.agent_scroll.clone();
    let field = ws.agent_field.clone();
    let hides = !crate::agent_panel::at_bottom(&scroll);
    let drawn = canvas(
        |_, _, _| (),
        move |at, _, window, cx| {
            // `at` is inside the box's 1pt border.
            let (left, edge) = (at.left() - px(1.), at.top() - px(1.));
            let panel = left - px(BOX_SIDE);
            let width = f32::from(at.size.width) + 2. * (BOX_SIDE + 1.);
            let (keys, caret) = field.read(cx).caret_share();
            let get = |a: &'static std::thread::LocalKey<Area>| a.with(|a| a.get());
            let end = get(&END).map(|b| b.bottom().into());
            let row = get(&ROW).zip(get(&WORDS));
            let now = cx.background_executor().now();
            let (taken, free) = place(edge.into(), scroll.bounds().bottom().into(), end, row, panel.into());
            let around = Around { keys, caret, taken: taken || hides, left: free, width: width.into(), ..around };
            paint_all(field.entity_id(), around, point(panel, edge), now, window, cx);
        },
    );
    Some(div().debug_selector(|| "snail".into()).absolute().top_0().left_0().right_0().h(px(0.)).child(drawn.size_full()).into_any_element())
}

/// Bring it up to `now`, and draw it. `at`: the panel's left, the box's top.
fn paint_all(field: EntityId, a: Around, at: Point<Pixels>, now: Instant, window: &mut Window, cx: &mut App) {
    let view = window.current_view();
    let calm = motion::ai_panel_still(cx);
    let clip = Bounds::from_corners(point(at.x, at.y - px(400.)), point(at.x + px(a.width as f32), at.y));
    let next = TRACKS.with_borrow_mut(|tracks| {
        let track = tracks.entry(field).or_insert_with(|| Track { snail: Snail::new(), zero: now, due: None, frame: None, still: None, shown: false });
        let t = now.saturating_duration_since(track.zero).as_secs_f64();
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            if calm {
                return still(track, a, t, at, window);
            }
            if track.still.take().is_some() {
                track.snail.away();
            }
            // Beside a row's words it only peeks, and hidden it isn't seen
            // coming: neither counts as the one that played.
            let comes = !track.snail.came() && !a.taken && a.left <= MARGIN;
            let how = if comes { super::next_arrival(cx) } else { Default::default() };
            track.snail.update(t, a, how);
            props(&track.snail, t, at, window);
            let pose = track.snail.pose(t);
            paint(Pose { x: pose.x.clamp(MARGIN, right_end(a.width)), ..pose }, 1., at, window);
            track.snail.next(t)
        })
    });
    // The pill has a mark while it's hidden: drawn once more when that
    // changes (it's above, and painted already).
    let changed = TRACKS.with_borrow_mut(|t| {
        t.get_mut(&field).is_some_and(|t| {
            let shown = t.snail.shown();
            std::mem::replace(&mut t.shown, shown) != shown
        })
    });
    if changed {
        window.on_next_frame(move |_, cx| cx.notify(view));
    }
    match next {
        Next::Frame | Next::Slow => {
            #[cfg(test)]
            ASKED.set((ASKED.get().0 + 1, ASKED.get().1));
            TRACKS.with_borrow_mut(|t| {
                if let Some(t) = t.get_mut(&field) {
                    t.due = None;
                }
            });
            // Every frame of a screen that shows 60 a second, every other of
            // one that shows 120; slow: half of those. (Well under a 60th,
            // and two: `now` is some way into its own frame.)
            frame(field, window, view, now + Duration::from_millis(if next == Next::Slow { 26 } else { 9 }));
        }
        Next::At(t) => wake(field, view, t, now, cx),
        Next::Never => {}
    }
}

/// Reduce Motion: whole poses, one fading into the other.
fn still(track: &mut Track, a: Around, t: f64, at: Point<Pixels>, window: &mut Window) -> Next {
    const FADES: f64 = 0.2;
    let (to, next) = track.snail.still(t, a);
    // (The first is just there.)
    let (_, was, since) = match track.still {
        None => (to, to, t - FADES),
        Some((now, _, _)) if now != to => (to, now, t),
        Some(s) => s,
    };
    track.still = Some((to, was, since));
    let far = ((t - since) / FADES).clamp(0., 1.);
    for (pose, much) in [(was, 1. - far), (to, far)] {
        if let Some(p) = pose.filter(|_| much > 0.) {
            let x = p.pose().x.max(a.left).min(right_end(a.width));
            paint(Pose { x, ..p.pose() }, much as f32, at, window);
        }
    }
    if far < 1. { Next::Frame } else { next }
}

/// Draw `view` for a movement, at the first of the screen's frames from
/// `from` on. One wait at a time: a draw for something else in between (a
/// word that arrives, a key) only brings it forward.
fn frame(field: EntityId, window: &Window, view: EntityId, from: Instant) {
    let waits = TRACKS.with_borrow_mut(|t| {
        t.get_mut(&field).is_none_or(|t| {
            let was = t.frame;
            t.frame = Some(was.map_or(from, |f| f.min(from)));
            was.is_some()
        })
    });
    if !waits {
        #[cfg(test)]
        WAITS.set(WAITS.get() + 1);
        wait(field, window, view);
    }
}

fn wait(field: EntityId, window: &Window, view: EntityId) {
    window.on_next_frame(move |window, cx| {
        let now = cx.background_executor().now();
        // (None: the panel closed.)
        let due = TRACKS.with_borrow_mut(|t| t.get_mut(&field).and_then(|t| t.frame.take_if(|f| *f <= now).map(|_| true).or(t.frame.map(|_| false))));
        if due == Some(false) {
            wait(field, window, view);
            return;
        }
        if due == Some(true) {
            cx.notify(view);
        }
        #[cfg(test)]
        WAITS.set(WAITS.get() - 1);
    });
}

/// Draw `view` again at `t` on the snail's clock, unless it's drawn for
/// something else by then.
fn wake(field: EntityId, view: EntityId, t: f64, now: Instant, cx: &mut App) {
    let due = TRACKS.with_borrow_mut(|tracks| {
        let track = tracks.get_mut(&field)?;
        let due = track.zero + Duration::from_secs_f64(t.max(0.)) + Duration::from_millis(1);
        (track.due.replace(due) != Some(due)).then_some(due)
    });
    let Some(due) = due else { return };
    #[cfg(test)]
    ASKED.set((ASKED.get().0, ASKED.get().1 + 1));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(due.saturating_duration_since(now)).await;
        cx.update(|cx| {
            let mine = TRACKS.with_borrow_mut(|t| t.get_mut(&field).is_some_and(|t| t.due.take_if(|d| *d == due).is_some()));
            if mine {
                cx.notify(view);
            }
        });
    })
    .detach();
}

// ---- its shapes ----

/// A place in the drawing's 24 x 24.
type At = (f64, f64);

/// The drawing's box, and the line its foot stands on.
const BOX: f64 = 24.;
const GROUND: f64 = 21.8;
const SHELL: At = (8.8, 13.);
/// The stalks: from their base to the eye's middle.
const STALKS: [(At, At); 2] = [((18., 12.), (16.4, 4.7)), ((20.6, 12.), (22.1, 4.7))];
const STALK_TOP: f64 = 5.;
const EYE: f64 = 2.6;
const EYE_LINE: f64 = 0.7;
const PUPIL: f64 = 1.35;

struct Colors {
    shell: Hsla,
    spiral: Hsla,
    body: Hsla,
    dark: Hsla,
    white: Hsla,
    pupil: Hsla,
}

fn colors() -> Colors {
    let c = if crate::theme::dark() { [0xb8628f, 0xfbe3ef, 0xdcb68c, 0x7a5230, 0xf7efe4, 0x1a120d] } else { [0x7a2d5c, 0xf0cfe0, 0xc48f5f, 0x8a5a34, 0xfffdf8, 0x2a1d14] };
    let [shell, spiral, body, dark, white, pupil] = c.map(|c| gpui::rgb(c).into());
    Colors { shell, spiral, body, dark, white, pupil }
}

/// A point scaled by `by` round `o`.
fn scaled(p: At, o: At, by: At) -> At {
    (o.0 + (p.0 - o.0) * by.0, o.1 + (p.1 - o.1) * by.1)
}

/// The groups of the drawing, each inside the one before.
impl Pose {
    pub(super) fn all(&self, p: At) -> At {
        let (lift, wide, tall) = self.squash;
        let p = scaled(p, (12., 21.), (wide, tall));
        (p.0, p.1 + lift)
    }

    pub(super) fn body(&self, p: At) -> At {
        self.all(scaled(p, (9., 14.), (self.body, self.body)))
    }

    fn stalk(&self, p: At) -> At {
        self.body(scaled(p, (0., 12.), (1., self.stalks)))
    }

    /// A blink closes the eye round its own middle.
    fn eye(&self, p: At, middle: f64) -> At {
        self.stalk(scaled(p, (0., middle), (1., self.open)))
    }

    fn shell(&self, p: At) -> At {
        let (sin, cos) = self.shell.to_radians().sin_cos();
        let (x, y) = (p.0 - SHELL.0, p.1 - SHELL.1);
        self.all((SHELL.0 + x * cos - y * sin, SHELL.1 + x * sin + y * cos))
    }
}

fn circle(c: At, r: f64) -> impl Iterator<Item = At> {
    const N: usize = 48;
    (0..N).map(move |i| (i as f64 / N as f64 * std::f64::consts::TAU).sin_cos()).map(move |(s, k)| (c.0 + r * k, c.1 + r * s))
}

/// A line with round ends, as the shape it covers.
fn stick(a: At, b: At, wide: f64) -> impl Iterator<Item = At> {
    const N: usize = 12;
    let along = (b.1 - a.1).atan2(b.0 - a.0);
    let end = move |c: At, from: f64| {
        (0..=N).map(move |i| {
            let (s, k) = (from + i as f64 / N as f64 * std::f64::consts::PI).sin_cos();
            (c.0 + wide / 2. * k, c.1 + wide / 2. * s)
        })
    };
    end(a, along + std::f64::consts::FRAC_PI_2).chain(end(b, along - std::f64::consts::FRAC_PI_2))
}

pub(super) fn spiral() -> impl Iterator<Item = At> {
    (0..=60).map(f64::from).map(|i| {
        let (r, a) = (0.5 + 5. * i / 60., i / 60. * 4.3 * std::f64::consts::PI);
        (SHELL.0 + r * a.cos(), SHELL.1 + r * a.sin())
    })
}

/// Paints in points, from the drawing's.
struct Pen<'a> {
    to: &'a dyn Fn(At) -> Point<Pixels>,
    alpha: f32,
}

impl Pen<'_> {
    fn fill(&self, shape: impl Iterator<Item = At>, color: Hsla, window: &mut Window) {
        let points: Vec<_> = shape.map(|p| (self.to)(p)).collect();
        let mut b = PathBuilder::fill();
        b.add_polygon(&points, true);
        self.paint(b, color, window);
    }

    /// From the first point through curves (control, to); straight where
    /// the two are the same.
    fn curves(&self, mut b: PathBuilder, from: At, rest: &[(At, At)], color: Hsla, window: &mut Window) {
        b.move_to((self.to)(from));
        for (by, to) in rest {
            if by == to { b.line_to((self.to)(*to)) } else { b.curve_to((self.to)(*to), (self.to)(*by)) }
        }
        self.paint(b, color, window);
    }

    fn paint(&self, b: PathBuilder, color: Hsla, window: &mut Window) {
        if let Ok(path) = b.build() {
            window.paint_path(path, color.opacity(self.alpha));
        }
    }
}

fn round(wide: f64) -> PathBuilder {
    let line = StrokeOptions { line_width: wide as f32, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    PathBuilder::fill().with_style(PathStyle::Stroke(line))
}

const FOOT: [(At, At); 11] = [
    ((1., 19.4), (4., 19.2)),
    ((14.5, 18.6), (14.5, 18.6)),
    ((16.4, 18.4), (16.4, 16.)),
    ((16.4, 13.4), (16.4, 13.4)),
    ((16.4, 10.4), (19.3, 10.4)),
    ((22.2, 10.4), (22.2, 13.4)),
    ((22.2, 16.4), (22.2, 16.4)),
    ((22.2, 21.8), (17., 21.8)),
    ((1.6, 21.8), (1.6, 21.8)),
    ((1., 21.8), (1., 21.4)),
    ((1., 21.4), (1., 21.4)),
];

/// The snail as `p`, `much` of it there, back to front.
fn paint(p: Pose, much: f32, at: Point<Pixels>, window: &mut Window) {
    if p.y < HIDDEN {
        paint_sized(p, SIDE, much, at, window);
    }
}

/// `paint` in a box `side` points wide, wherever it is (the welcome
/// screen's is larger). `at`: where `p`'s 0, 0 is.
pub(crate) fn paint_sized(p: Pose, side: f64, much: f32, at: Point<Pixels>, window: &mut Window) {
    let alpha = much * p.seen as f32;
    if alpha <= 0. {
        return;
    }
    let c = colors();
    let k = side / BOX;
    let to = |q: At| at + point(px((p.x + q.0 * k) as f32), px((p.y + (q.1 - GROUND) * k) as f32));
    let pen = Pen { to: &to, alpha };
    let line = k * p.body;

    for (base, eye) in STALKS {
        pen.fill(stick(base, (eye.0, STALK_TOP), 1.7).map(|q| p.stalk(q)), c.body, window);
        if p.smile < 1. {
            let pen = Pen { to: &to, alpha: alpha * (1. - p.smile as f32) };
            let look = (eye.0 + p.look.0, eye.1 + p.look.1);
            for (middle, r, color) in [(eye, EYE + EYE_LINE / 2., c.dark), (eye, EYE - EYE_LINE / 2., c.white), (look, PUPIL, c.pupil)] {
                pen.fill(circle(middle, r).map(|q| p.eye(q, eye.1)), color, window);
            }
        }
        if p.smile > 0. {
            let pen = Pen { to: &to, alpha: alpha * p.smile as f32 };
            let q = |x: f64, y: f64| p.stalk((eye.0 + x, y));
            pen.curves(round(1.5 * line), q(-2.1, 5.95), &[(q(0., 2.59), q(2.1, 5.95))], color::foreground(), window);
        }
    }
    let foot = FOOT.map(|(a, b)| (p.body(a), p.body(b)));
    pen.curves(PathBuilder::fill(), p.body((1., 21.4)), &foot, c.body, window);
    pen.curves(round(0.7 * line), p.body((19., 14.7)), &[(p.body((20.3, 15.9)), p.body((21.3, 14.6)))], c.dark, window);

    pen.fill(circle(SHELL, 7.1).map(|q| p.shell(q)), c.shell, window);
    let mut coil = spiral().map(|q| p.shell(q));
    if let Some(first) = coil.next() {
        let rest: Vec<_> = coil.map(|q| (q, q)).collect();
        pen.curves(round(1.45 * k), first, &rest, c.spiral, window);
    }
}

const LEAF: (f64, f64) = (160., 40.);
const BITTEN: [(At, f64); 3] = [((5., 15.), 6.), ((9., 25.), 6.), ((13., 10.), 6.5)];

/// What's behind the snail: its trail and the leaf.
fn props(s: &Snail, t: f64, at: Point<Pixels>, window: &mut Window) {
    let c = colors();
    let trail = s.at(P::Trail, t);
    let (from, to) = (s.trail_from + 4., s.at(P::X, t) + 6.);
    if trail > 0.01 && to > from {
        let b = Bounds::from_corners(at + point(px(from as f32), px(-2.)), at + point(px(to as f32), px(0.)));
        window.paint_quad(fill(b, c.shell.opacity(0.55 * trail as f32)).corner_radii(px(1.)));
    }
    let grown = s.at(P::Leaf, t);
    if grown > 0.01 {
        let to = |q: At| {
            let q = scaled(q, (20., LEAF.1), (grown, grown));
            at + point(px((LEAF.0 + q.0) as f32), px((q.1 - LEAF.1) as f32))
        };
        let pen = Pen { to: &to, alpha: 1. };
        let (blade, stem): (Hsla, Hsla) = if crate::theme::dark() { (rgb(0xa9bd68).into(), rgb(0x5d6c2c).into()) } else { (rgb(0x66792f).into(), rgb(0x46541d).into()) };
        pen.curves(round(2.2 * grown), (20., 40.), &[((21., 33.), (21., 28.))], stem, window);
        let mut b = PathBuilder::fill();
        b.move_to(to((21., 30.)));
        b.cubic_bezier_to(to((12., 3.)), to((6., 29.)), to((3., 14.)));
        b.cubic_bezier_to(to((21., 30.)), to((26., 5.)), to((34., 18.)));
        pen.paint(b, blade, window);
        pen.curves(round(1.3 * grown), (20.5, 28.), &[((18., 16.), (13., 7.))], stem, window);
        // Eaten: the panel shows there.
        for (_, (middle, r)) in BITES.into_iter().zip(BITTEN).filter(|(b, _)| s.at(*b, t) > 0.5) {
            pen.fill(circle(middle, r), color::agent_surface(), window);
        }
    }
}

#[cfg(test)]
#[path = "draw_tests.rs"]
mod tests;
