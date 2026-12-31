//! The line that draws itself: the AI panel's one sign that the assistant
//! does something (the owner, 2026-12-29): a book, a pencil or a tick, drawn
//! once and then standing still. Thinking has its own mark (`thinking_mark`).
//! In the steps' pill (`step_pill`), and in the two places that say the
//! state without it (`Beside`).
//!
//! **It moves in the scene.** The line is cut into short pieces, each a
//! `TimedTransformation` whose alpha passes from 0 to 1 at its own moment
//! (GPUI clamps an alpha, so a steep ramp is a step that's anywhere in the
//! period). So the window is never rendered again while it's drawn, but
//! once when a picture is finished: then it's one still drawing, and no
//! frame is asked for. Under Reduce Motion it's the finished picture at once.
//!
//! GPUI's clock can't be started at will, so the period is made to begin
//! as the picture does (`Clock`).

use crate::agent_panel::Line;
use crate::app::Workspace;
use crate::design::{color, icon, motion};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::cell::RefCell;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Points square, and the drawing's own units too.
pub(crate) const SIDE: f32 = 16.;
const STROKE: f32 = 1.5;
const FPS: f32 = 60.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picture {
    /// Reading, searching.
    Book,
    /// Writing: the answer, or in a note.
    Pencil,
    /// Done.
    Tick,
}

use Picture::*;

impl Picture {
    const ALL: [Picture; 3] = [Book, Pencil, Tick];

    fn name(self) -> &'static str {
        match self {
            Book => "line-book",
            Pencil => "line-pencil",
            Tick => "line-tick",
        }
    }

    /// One line, in a 16 x 16 box.
    fn path(self) -> &'static str {
        match self {
            Book => "M8 4.2C6.6 3 4.4 2.8 2.2 3.2V12.4C4.4 12 6.6 12.2 8 13.4C9.4 12.2 11.6 12 13.8 12.4V3.2C11.6 2.8 9.4 3 8 4.2V13.2",
            Pencil => "M2.6 13.4L3.4 10.4L11.2 2.6L13.4 4.8L5.6 12.6L2.6 13.4H13.4",
            Tick => "M3 8.6L6.4 12L13 4.6",
        }
    }

    /// Drawn in this many seconds.
    fn takes(self) -> f32 {
        match self {
            Book | Pencil => 1.,
            Tick => 0.5,
        }
    }

    /// Into how many pieces it's cut.
    fn pieces(self) -> usize {
        match self {
            Book => 28,
            Pencil => 24,
            Tick => 10,
        }
    }

    /// When it's finished, begun at `since`: from then on it's still.
    pub fn finished(self, since: Instant) -> Instant {
        since + Duration::from_secs_f32(self.takes())
    }
}

/// What shows what the assistant does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mark {
    /// Thinking, and any state with no picture of its own.
    Thinking,
    /// A tool's step that reads or writes.
    Line(Picture),
    /// The answer being written: the pencil too, but no tool's.
    Answer,
    /// An icon (Lucide's name), for a tool that has no picture.
    Named(&'static str),
    /// Nothing: a turn that was stopped, or where nothing worked.
    Gone,
}

/// The mark of a tool's step. Its icon where it neither reads nor writes.
pub(crate) fn of_tool(tool: &str) -> Mark {
    use crate::live_steps::Kind;
    match tool {
        "move_note" | "delete_note" => Mark::Named(crate::step_pill::icon_of(tool)),
        "add_page" => Mark::Line(Pencil),
        crate::attachments::TOOL | crate::past_chats::TOOL => Mark::Line(Book),
        _ => match Kind::of_tool(tool) {
            Kind::Search | Kind::Read | Kind::Web | Kind::Page | Kind::PageMissed => Mark::Line(Book),
            Kind::Edit => Mark::Line(Pencil),
            Kind::Other => Mark::Named(crate::step_pill::icon_of(tool)),
        },
    }
}

/// The mark of a state between steps.
pub(crate) fn of_state(a: &crate::chat::Activity) -> Mark {
    if matches!(a, crate::chat::Activity::Answering) { Mark::Answer } else { Mark::Thinking }
}

impl Mark {
    /// The picture that draws itself, if it's one.
    fn picture(self) -> Option<Picture> {
        match self {
            Mark::Line(p) => Some(p),
            Mark::Answer => Some(Pencil),
            Mark::Thinking | Mark::Named(_) | Mark::Gone => None,
        }
    }

    /// Its colour: a tool's is the icon's plum while its step runs (the
    /// owner, 2026-12-30), as the thinking circles are; the answer's pencil
    /// is grey, as the words are.
    fn ink(self) -> Hsla {
        match self {
            Mark::Thinking | Mark::Line(_) | Mark::Named(_) => color::plum(),
            Mark::Answer | Mark::Gone => color::muted_foreground(),
        }
    }
}

// ---- its shape ----

type At = (f32, f32);

/// The path as short straight lines. Only what the three use: M, L, H, V,
/// Q and C, absolute.
fn points(path: &str) -> Vec<At> {
    let mut out: Vec<At> = Vec::new();
    let mut rest = path;
    while let Some(c) = rest.chars().next() {
        let end = rest[1..].find(|c: char| c.is_ascii_alphabetic()).map_or(rest.len(), |i| i + 1);
        let n: Vec<f32> = rest[1..end].split_whitespace().filter_map(|n| n.parse().ok()).collect();
        rest = &rest[end..];
        let from = out.last().copied().unwrap_or_default();
        match (c, &n[..]) {
            ('M' | 'L', &[x, y]) => out.push((x, y)),
            ('H', &[x]) => out.push((x, from.1)),
            ('V', &[y]) => out.push((from.0, y)),
            ('Q', &[a, b, x, y]) => curve(&mut out, 4, |t, u| (u * u * from.0 + 2. * u * t * a + t * t * x, u * u * from.1 + 2. * u * t * b + t * t * y)),
            ('C', &[a, b, c, d, x, y]) => curve(&mut out, 16, |t, u| {
                let at = |p: f32, q: f32, r: f32, s: f32| u * u * u * p + 3. * u * u * t * q + 3. * u * t * t * r + t * t * t * s;
                (at(from.0, a, c, x), at(from.1, b, d, y))
            }),
            _ => debug_assert!(false, "{c}{n:?}"),
        }
    }
    out
}

fn curve(out: &mut Vec<At>, steps: usize, at: impl Fn(f32, f32) -> At) {
    out.extend((1..=steps).map(|i| i as f32 / steps as f32).map(|t| at(t, 1. - t)));
}

fn apart(a: At, b: At) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn length(line: &[At]) -> f32 {
    line.windows(2).map(|w| apart(w[0], w[1])).sum()
}

/// The part of `line` from `from` to `to` along it.
fn cut(line: &[At], from: f32, to: f32) -> Vec<At> {
    let mut out = Vec::new();
    let mut gone = 0.;
    for w in line.windows(2) {
        let long = apart(w[0], w[1]);
        let on = |at: f32| {
            let t = ((at - gone) / long.max(f32::EPSILON)).clamp(0., 1.);
            (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)
        };
        if gone + long > from && gone < to {
            if out.is_empty() {
                out.push(on(from));
            }
            out.push(on(to));
        }
        gone += long;
    }
    out
}

/// Each piece goes this far into the ones beside it, so no seam shows.
const LAP: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Whole,
    Piece(usize),
}

/// The name a part is drawn under; `Assets` makes its SVG from it (`svg`).
fn file(p: Picture, part: Part) -> SharedString {
    let name = p.name();
    match part {
        Part::Whole => format!("{name}.svg"),
        Part::Piece(i) => format!("{name}/piece/{i}.svg"),
    }
    .into()
}

/// The SVG called `path`, if it's one of the line's.
pub(crate) fn svg_of(path: &str) -> Option<String> {
    let mut parts = path.strip_suffix(".svg")?.split('/');
    let name = parts.next()?;
    let p = Picture::ALL.into_iter().find(|p| p.name() == name)?;
    let (kind, i) = (parts.next(), parts.next().and_then(|i| i.parse().ok()).filter(|i| *i < p.pieces()));
    let drawn = match (kind, i) {
        (None, _) => format!(r#"<path d="{}" stroke-width="{STROKE}" stroke-linecap="round"/>"#, p.path()),
        (Some("piece"), Some(i)) => piece(p, i),
        _ => return None,
    };
    Some(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-linejoin="round">{drawn}</svg>"##))
}

/// One piece: cut straight, but the line's own two ends are round.
fn piece(p: Picture, i: usize) -> String {
    use std::fmt::Write;
    let line = points(p.path());
    let (n, long) = (p.pieces(), length(&line));
    let at = |i: usize| long * i as f32 / n as f32;
    let part = cut(&line, at(i) - LAP, at(i + 1) + LAP);
    let mut out = String::from(r#"<path d=""#);
    for (k, (x, y)) in part.iter().enumerate() {
        let _ = write!(out, "{}{x:.3} {y:.3}", if k == 0 { 'M' } else { 'L' });
    }
    let _ = write!(out, r#"" stroke-width="{STROKE}"/>"#);
    let ends = [(i == 0).then(|| line.first()), (i + 1 == n).then(|| line.last())];
    for (x, y) in ends.into_iter().flatten().flatten() {
        let _ = write!(out, r##"<circle cx="{x}" cy="{y}" r="{}" fill="#000" stroke="none"/>"##, STROKE / 2.);
    }
    out
}

// ---- how it moves ----

/// When `far` (0 to 1) of the line is drawn, as a share of the time it
/// takes: cubic-bezier(.6, 0, .2, 1), read the other way round.
fn when(far: f32) -> f32 {
    let of = |a: f32, b: f32, u: f32| 3. * (1. - u) * (1. - u) * u * a + 3. * (1. - u) * u * u * b + u * u * u;
    let (mut low, mut high) = (0., 1.);
    for _ in 0..24 {
        let u = (low + high) / 2.;
        if of(0., 1., u) < far { low = u } else { high = u }
    }
    of(0.6, 0.2, (low + high) / 2.)
}

/// `when` at each piece's two ends.
fn moments(p: Picture) -> &'static [f32] {
    static ALL: LazyLock<[Vec<f32>; 3]> = LazyLock::new(|| Picture::ALL.map(|p| (0..=p.pieces()).map(|i| when(i as f32 / p.pieces() as f32)).collect()));
    &ALL[p as usize]
}

/// GPUI counts a period from the app's start, for everything: this one is
/// made a little longer or shorter, so that one of its rounds begins just
/// when the picture does.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Clock {
    period: Duration,
    /// How far into the period the picture begins: 0, but in the app's
    /// first seconds.
    begins: f32,
}

impl Clock {
    /// `ran`: how long GPUI's clock had run when the picture began.
    fn new(ran: Duration, about: f32) -> Clock {
        let rounds = (ran.as_secs_f64() / f64::from(about)).round();
        if rounds < 1. {
            return Clock { period: Duration::from_secs_f32(about), begins: ran.as_secs_f32() };
        }
        Clock { period: ran.div_f64(rounds), begins: 0. }
    }

    /// An alpha from 0 to 1 between these two seconds of the picture's.
    fn fades(self, from: f32, to: f32) -> TimedTransformation {
        let slope = 1. / (to - from).max(0.001);
        let at = |t: f32| Transformation::alpha((t - self.begins - from) * slope);
        TimedTransformation::new(self.period).from(at(0.)).to(at(self.period.as_secs_f32())).with_max_fps(FPS)
    }
}

/// A period of `about` seconds that begins a round just then: `ran` into the
/// scene's clock.
pub(crate) fn round_from(ran: Duration, about: f32) -> Duration {
    Clock::new(ran, about).period
}

/// A picture that's drawn once has this long a period: it's long finished,
/// and drawn as a still one, before a second round.
const ONCE: f32 = 16.;

/// `p` in `ink`, begun at `since`; none: finished.
fn view(p: Picture, ink: Hsla, since: Option<Instant>, cx: &App) -> AnyElement {
    let now = cx.background_executor().now();
    let since = since.filter(|&s| !motion::ai_panel_still(cx) && now < p.finished(s));
    let clock = since.zip(crate::ai_mark::elapsed(cx)).map(|(s, ran)| Clock::new(ran.saturating_sub(now.saturating_duration_since(s)), ONCE));
    // A picture made without a screen has no frames: the moment, by hand.
    #[cfg(test)]
    let frozen = tests::FROZEN.get().then(|| crate::ai_mark::elapsed(cx)).flatten();
    let moves = |t: TimedTransformation| {
        move |s: Svg| {
            #[cfg(test)]
            if let Some(ran) = frozen {
                return s.with_transformation(tests::at(t, ran));
            }
            s.with_timed_transformation(t)
        }
    };
    let layer = |part: Part| svg().path(file(p, part)).absolute().top_0().left_0().size(px(SIDE)).text_color(ink);
    let layers: Vec<_> = match clock {
        None => vec![layer(Part::Whole)],
        Some(c) => {
            let takes = p.takes();
            moments(p).windows(2).enumerate().map(|(i, w)| layer(Part::Piece(i)).map(moves(c.fades(w[0] * takes, w[1] * takes)))).collect()
        }
    };
    div()
        .debug_selector(move || p.name().into())
        .relative()
        .flex_none()
        .size(px(SIDE))
        .children(layers)
        // For the tests: whether it moves.
        .when(clock.is_some(), |d| d.child(div().absolute().size_full().debug_selector(|| "mark-moving".into())))
        .into_any_element()
}

/// `m`, whatever it is.
pub(crate) fn mark(m: Mark, since: Option<Instant>, cx: &App) -> Option<AnyElement> {
    match m {
        Mark::Thinking => Some(crate::thinking_mark::view(since, cx)),
        Mark::Line(_) | Mark::Answer => m.picture().map(|p| view(p, m.ink(), since, cx)),
        Mark::Named(n) => Some(icon(n, SIDE, m.ink()).debug_selector(move || format!("mark-{n}")).into_any_element()),
        Mark::Gone => None,
    }
}

// ---- once it's finished ----

/// Draws the window once more when a picture is finished, so nothing asks
/// for frames after it; and now and then while the circles move, which
/// keeps them together.
#[derive(Default)]
pub(crate) struct Rest(Option<(Instant, Task<()>)>);

impl Rest {
    /// `m` was begun at `since` and is drawn now.
    pub fn after(&mut self, m: Mark, since: Instant, cx: &mut Context<Workspace>) {
        let now = cx.background_executor().now();
        let end = match m {
            // (Any that's on its way will do.)
            Mark::Thinking if self.0.as_ref().is_some_and(|w| w.0 > now) => return,
            Mark::Thinking => crate::thinking_mark::again(cx).map(|wait| now + wait),
            _ if motion::ai_panel_still(cx) => None,
            _ => m.picture().map(|p| p.finished(since)).filter(|end| *end > now),
        };
        // (One that woke too early waits again.)
        if end == self.0.as_ref().filter(|w| !w.1.is_ready()).map(|w| w.0) {
            return;
        }
        self.0 = end.map(|end| {
            let wait = end.saturating_duration_since(now);
            let task = cx.spawn(async move |ws, cx| {
                cx.background_executor().timer(wait + Duration::from_millis(1)).await;
                let _ = ws.update(cx, |_, cx| cx.notify());
            });
            (end, task)
        });
    }
}

// ---- where there's no pill ----

/// The mark at the transcript's end (the last-three look) and above the
/// message field: which one, since when.
#[derive(Default)]
pub(crate) struct Beside(RefCell<Option<(Mark, Instant, Rest)>>);

impl Beside {
    /// The state's mark now, on the panel.
    pub fn draw(&self, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
        let now = cx.background_executor().now();
        let m = {
            let c = ws.chat.read(cx);
            c.running_step().and_then(|at| c.agent_log.get(at)).and_then(|l: &Line| crate::live_steps::tool_of(l)).map_or_else(|| of_state(&c.activity), of_tool)
        };
        let mut held = self.0.borrow_mut();
        let (was, since, rest) = held.get_or_insert_with(|| (m, now, Rest::default()));
        if *was != m {
            (*was, *since) = (m, now);
        }
        rest.after(m, *since, cx);
        div().flex_none().size(px(SIDE)).children(mark(m, Some(*since), cx)).into_any_element()
    }

    /// It isn't shown: the next one begins anew.
    pub fn gone(&self) {
        self.0.take();
    }
}

#[cfg(test)]
#[path = "line_mark_tests.rs"]
pub(crate) mod tests;
