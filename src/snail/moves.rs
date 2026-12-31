//! How the snail moves (the owner's page of 2026-12-28). Only numbers: no
//! drawing, no clock of its own, so all of it can be tested.
//!
//! Every part of it (where it stands, its shell's turn, its stalks, …) is a
//! `Part`: a value and the moves planned for it. A new move starts from
//! wherever the value is by then, also in the middle of another one, so a
//! new state glides in and nothing jumps.

use std::collections::VecDeque;

// ---- curves ----

pub(crate) type Ease = fn(f64) -> f64;

/// CSS's `cubic-bezier(x1, y1, x2, y2)` at `x`.
pub(crate) fn bezier(x: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let on = |a: f64, b: f64, s: f64| 3. * (1. - s) * (1. - s) * s * a + 3. * (1. - s) * s * s * b + s * s * s;
    let (mut low, mut high) = (0f64, 1f64);
    for _ in 0..30 {
        let mid = (low + high) / 2.;
        if on(x1, x2, mid) < x { low = mid } else { high = mid }
    }
    on(y1, y2, (low + high) / 2.)
}

/// Quick, then slower and slower.
pub(crate) fn soft(x: f64) -> f64 {
    bezier(x, 0.22, 1., 0.36, 1.)
}
pub(crate) fn in_out(x: f64) -> f64 {
    bezier(x, 0.42, 0., 0.58, 1.)
}
/// The eyes' own.
pub(crate) fn glance(x: f64) -> f64 {
    bezier(x, 0.6, 0., 0.2, 1.)
}
pub(crate) fn ease_in(x: f64) -> f64 {
    bezier(x, 0.42, 0., 1., 1.)
}
pub(crate) fn ease_out(x: f64) -> f64 {
    bezier(x, 0., 0., 0.58, 1.)
}
fn rolls(x: f64) -> f64 {
    bezier(x, 0.2, 0.5, 0.4, 1.)
}
pub(crate) fn even(x: f64) -> f64 {
    x.clamp(0., 1.)
}

// ---- one part ----

#[derive(Clone, Copy)]
struct Move {
    start: f64,
    over: f64,
    to: f64,
    ease: Ease,
}

impl Move {
    fn end(&self) -> f64 {
        self.start + self.over
    }
}

pub(crate) struct Part {
    from: f64,
    moves: VecDeque<Move>,
}

impl Part {
    fn new(from: f64) -> Part {
        Part { from, moves: VecDeque::new() }
    }

    pub fn at(&self, t: f64) -> f64 {
        self.moves.iter().take_while(|m| m.start <= t).fold(self.from, |v, m| {
            let far = if m.over <= 0. { 1. } else { (m.ease)((t - m.start) / m.over) };
            v + (m.to - v) * far
        })
    }

    /// Where it ends up.
    pub fn goal(&self) -> f64 {
        self.moves.back().map_or(self.from, |m| m.to)
    }

    fn go(&mut self, start: f64, over: f64, to: f64, ease: Ease) {
        if self.goal() != to {
            self.moves.push_back(Move { start, over, to, ease });
        }
    }

    /// What hasn't begun by `t` never does; what has, goes on.
    fn drop_planned(&mut self, t: f64) {
        self.moves.retain(|m| m.start < t);
    }

    fn busy(&self, t: f64) -> bool {
        self.moves.iter().any(|m| m.start <= t && t < m.end())
    }

    /// When a planned move begins.
    fn next(&self, t: f64) -> Option<f64> {
        self.moves.iter().map(|m| m.start).find(|s| *s > t)
    }

    /// Forget the moves that are over.
    fn tidy(&mut self, t: f64) {
        while self.moves.front().is_some_and(|m| m.end() <= t) {
            self.from = self.moves.pop_front().map_or(self.from, |m| m.to);
        }
    }
}

/// The parts. Places in points; `Look*` and `Lift` in the drawing's units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum P {
    /// Its box's left edge, from the panel's.
    X,
    /// How far below the edge it stands on.
    Y,
    /// The shell's turn, in degrees.
    Shell,
    /// The body's size: `IN` is inside the shell.
    Body,
    Stalks,
    LookX,
    LookY,
    /// The squash: higher, wider, taller.
    Lift,
    Wide,
    Tall,
    Smile,
    /// How much of it is there.
    Seen,
    /// The line behind it.
    Trail,
    Leaf,
    Bite1,
    Bite2,
    Bite3,
}
const PARTS: usize = 17;

pub(crate) const BITES: [P; 3] = [P::Bite1, P::Bite2, P::Bite3];

/// The body and the stalks drawn in.
const IN: f64 = 0.2;
const STALKS_IN: f64 = 0.05;
/// How much lower the shell sits without the body under it.
const SITS: f64 = 3.7;
/// Low enough to be hidden behind the box.
pub(crate) const HIDDEN: f64 = 60.;
/// Where it stands when nothing else says so.
pub(crate) const HOME: f64 = 110.;
/// Its box, and how far from the panel's sides that stays: on the box's
/// straight part.
pub(crate) const SIDE: f64 = 52.;
pub(crate) const MARGIN: f64 = 24.;

// ---- what it does ----

/// How it comes, when the panel opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Arrival {
    #[default]
    Peek,
    Roll,
    Walk,
    Leaf,
    Wake,
}

pub(crate) const ARRIVALS: [Arrival; 5] = [Arrival::Peek, Arrival::Roll, Arrival::Walk, Arrival::Leaf, Arrival::Wake];

impl Arrival {
    /// As it's kept (`super::LAST_KEY`).
    pub fn name(self) -> &'static str {
        match self {
            Arrival::Peek => "peek",
            Arrival::Roll => "roll",
            Arrival::Walk => "walk",
            Arrival::Leaf => "leaf",
            Arrival::Wake => "wake",
        }
    }

    /// In seconds, with everything put away again.
    fn lasts(self) -> f64 {
        match self {
            Arrival::Peek => 5.8,
            Arrival::Roll => 5.7,
            Arrival::Walk => 6.5,
            Arrival::Leaf => 8.3,
            Arrival::Wake => 6.6,
        }
    }
}

/// What the assistant does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Act {
    Thinking,
    /// A note read or changed, a search: any tool.
    Reading,
    Writing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    /// The panel isn't open, or the snail hasn't come yet.
    Away,
    Arriving(Arrival),
    Idle,
    Typing,
    Ai(Act),
    Done,
    Ducked,
    Resting,
}

/// What's around it, looked at each time it's drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Around {
    /// What a running turn does.
    pub ai: Option<Act>,
    /// The last turn went through: neither stopped nor failed.
    pub well: bool,
    /// How much the answer has said; more means words arrive.
    pub words: usize,
    /// Changes with every key in the field.
    pub keys: u64,
    /// Where the caret is, from 0 at the text's left to 1 at its right;
    /// none in an empty field.
    pub caret: Option<f32>,
    /// Something needs its place.
    pub taken: bool,
    /// The furthest left it may stand: right of the words of a row that
    /// lies above the box (`MARGIN` without one).
    pub left: f64,
    /// The panel's width.
    pub width: f64,
}

impl Around {
    /// Its place is taken too when there's no room beside a row's words.
    fn with_room(mut self) -> Around {
        self.left = self.left.max(MARGIN);
        self.taken |= self.left > right_end(self.width);
        self
    }

    /// The first place from `HOME` on that's free, with room for a row's
    /// words to grow a little (its number does).
    fn home(&self) -> f64 {
        let free = if self.left > MARGIN { (self.left + SPARE).min(right_end(self.width)) } else { self.left };
        free.max(HOME)
    }
}

/// What comes by itself at its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beat {
    /// To the other side, while thinking; between two lines, reading.
    Look,
    Turn,
    Blink,
    /// The eyes up again, after the last key.
    Up,
    Rest,
    Idle,
    /// Look again whether something changed.
    Check,
}

/// When it has to be drawn again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Next {
    /// Something moves.
    Frame,
    /// Only the shell turns or the eyes wander, as they do for as long as
    /// the assistant works: half as often will do.
    Slow,
    /// Still until then.
    At(f64),
    Never,
}

/// How much a row's words may grow before it has to move again.
const SPARE: f64 = 8.;
const LEFT_ALONE: f64 = 20.;
const KEY_PAUSE: f64 = 1.5;
/// A state of the assistant's stays at least this long, and a free place is
/// free only after this: neither flickers.
const HOLDS: f64 = 0.4;
const BLINK: (f64, f64) = (0.09, 0.11);
pub(crate) const STEP: f64 = 0.735;
const STRIDE: f64 = 18.5;

pub(crate) struct Snail {
    parts: [Part; PARTS],
    blinks: Vec<f64>,
    beats: Vec<(f64, Beat)>,
    doing: Doing,
    /// Since when, and since when its place has been free.
    since: f64,
    free: Option<f64>,
    last: Around,
    /// The words there were when the last step began.
    walked: usize,
    /// The side it looks to.
    side: u32,
    /// The left end of the line behind it.
    pub trail_from: f64,
    chance: u32,
}

impl Snail {
    pub fn new() -> Snail {
        let mut parts: [Part; PARTS] = std::array::from_fn(|_| Part::new(0.));
        for (p, v) in [(P::X, HOME), (P::Y, HIDDEN), (P::Body, 1.), (P::Stalks, 1.), (P::Wide, 1.), (P::Tall, 1.), (P::Seen, 1.)] {
            parts[p as usize] = Part::new(v);
        }
        Snail { parts, blinks: vec![], beats: vec![], doing: Doing::Away, since: 0., free: None, last: Around::default(), walked: 0, side: 0, trail_from: HOME, chance: 7 }
    }

    pub fn at(&self, p: P, t: f64) -> f64 {
        self.parts[p as usize].at(t)
    }

    fn go(&mut self, p: P, start: f64, over: f64, to: f64, ease: Ease) {
        self.parts[p as usize].go(start, over, to, ease);
    }

    /// At once, at `start`; only for what can't be seen then.
    fn set(&mut self, p: P, start: f64, to: f64) {
        self.go(p, start, 0., to, even);
    }

    fn look(&mut self, start: f64, over: f64, x: f64, y: f64) {
        self.go(P::LookX, start, over, x, glance);
        self.go(P::LookY, start, over, y, glance);
    }

    fn squash(&mut self, start: f64, over: f64, (lift, wide, tall): (f64, f64, f64), ease: Ease) {
        self.go(P::Lift, start, over, lift, ease);
        self.go(P::Wide, start, over, wide, ease);
        self.go(P::Tall, start, over, tall, ease);
    }

    /// How open the eyes are: 1, and .08 in a blink's middle.
    pub fn open(&self, t: f64) -> f64 {
        let (down, up) = BLINK;
        self.blinks.iter().map(|b| t - b).filter(|i| (0. ..down + up).contains(i)).fold(1., |o, i| {
            o * (1. - 0.92 * if i < down { glance(i / down) } else { 1. - glance((i - down) / up) })
        })
    }

    /// Whether it's to be seen, so the pill needs no mark. (Not from the
    /// moment it begins to hide.)
    pub fn shown(&self) -> bool {
        !matches!(self.doing, Doing::Away | Doing::Ducked)
    }

    /// Whether it has come since the panel opened.
    pub fn came(&self) -> bool {
        self.doing != Doing::Away
    }

    fn hop(&mut self, t: f64) {
        self.squash(t, 0.18, (-2.6, 1., 1.), ease_out);
        self.squash(t + 0.18, 0.18, (0., 1.06, 0.92), ease_in);
        self.squash(t + 0.36, 0.2, (0., 1., 1.), ease_out);
    }

    fn step(&mut self, t: f64, long: f64, to: f64) {
        self.squash(t, 0.45 * long, (0., 1.09, 0.96), in_out);
        self.squash(t + 0.5 * long, 0.45 * long, (0., 1., 1.), in_out);
        self.go(P::X, t + 0.25 * long, 0.7 * long, to, in_out);
        // The line behind it stays while it walks, and goes when it stops.
        self.parts[P::Trail as usize].drop_planned(t);
        self.go(P::Trail, t, 0.15, 1., even);
        self.go(P::Trail, t + long, 1.5, 0., even);
    }

    /// 0 to 1, another one each time.
    fn random(&mut self) -> f64 {
        self.chance = self.chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        f64::from((self.chance >> 16) & 0x7fff) / 32_768.
    }

    fn beat(&mut self, at: f64, b: Beat) {
        self.beats.retain(|x| x.1 != b);
        self.beats.push((at, b));
    }

    // ---- arriving ----

    /// It comes (it's `Away`: nothing of it is there yet).
    fn arrive(&mut self, how: Arrival, t: f64) {
        // Beside a row's words there's only room to stand.
        let how = if self.last.left > MARGIN { Arrival::Peek } else { how };
        match how {
            Arrival::Peek => {
                self.set(P::X, t, self.last.home());
                self.go(P::Y, t + 0.5, 0.45, 31., soft);
                self.go(P::Y, t + 2.8, 0.55, 0., soft);
                self.look(t + 1.1, 0.3, -1.1, 0.);
                self.look(t + 1.65, 0.3, 1.1, 0.);
                self.look(t + 2.2, 0.3, 0., -0.2);
                self.look(t + 4., 0.3, 0., 0.);
                self.squash(t + 3.2, 0.15, (0., 1.05, 0.94), in_out);
                self.squash(t + 3.35, 0.2, (0., 1., 1.), in_out);
                self.blinks.extend([t + 2.55, t + 5.2, t + 5.55]);
            }
            Arrival::Roll => {
                self.alone(t, 40., -140., 0.4);
                self.go(P::Y, t + 0.4, 0.42, SITS, ease_in);
                self.go(P::Y, t + 0.82, 0.24, -16., ease_out);
                self.go(P::Y, t + 1.06, 0.24, SITS, ease_in);
                self.go(P::X, t + 0.82, 0.24, 46., ease_out);
                self.go(P::X, t + 1.06, 0.24, 52., ease_in);
                self.go(P::X, t + 1.3, 1.3, 170., rolls);
                self.set(P::Shell, t, -544.);
                self.go(P::Shell, t + 0.4, 0.95, -484., even);
                self.go(P::Shell, t + 1.35, 1.25, 0., rolls);
                self.go(P::Y, t + 2.7, 0.4, 0., soft);
                self.go(P::Body, t + 2.7, 0.5, 1., soft);
                self.go(P::Stalks, t + 3.05, 0.5, 1., soft);
                self.look(t + 3.7, 0.3, -1., 0.);
                self.look(t + 4.3, 0.3, 1., 0.);
                self.look(t + 4.9, 0.3, 0., 0.);
                self.blinks.push(t + 5.4);
            }
            Arrival::Walk => {
                self.set(P::X, t, 26.);
                self.go(P::Y, t + 0.3, 0.7, 0., soft);
                self.trail_from = 26.;
                for i in 0..6 {
                    self.step(t + 1.1 + 0.75 * f64::from(i), 0.75, 26. + 19. * f64::from(i + 1));
                }
                self.look(t + 0.8, 0.3, 0.8, 0.);
                self.look(t + 5.7, 0.3, 0., 0.);
                self.blinks.push(t + 6.2);
            }
            Arrival::Leaf => {
                self.set(P::X, t, 110.);
                self.go(P::Y, t, 0.5, 0., soft);
                self.go(P::Leaf, t + 0.4, 0.9, 1., soft);
                self.look(t + 1.2, 0.3, 1.1, 0.3);
                for (b, at) in BITES.into_iter().zip([2.3, 3.4, 4.5]) {
                    self.squash(t + at, 0.3, (0., 1.1, 0.95), in_out);
                    self.squash(t + at + 0.45, 0.3, (0., 1., 1.), in_out);
                    self.set(b, t + at + 0.3, 1.);
                }
                self.look(t + 5.7, 0.3, 0., 0.);
                self.go(P::Smile, t + 6., 0.1, 1., even);
                self.go(P::Smile, t + 8., 0.1, 0., even);
                self.hop(t + 6.1);
                self.go(P::Leaf, t + 7.6, 0.7, 0., in_out);
            }
            Arrival::Wake => {
                self.alone(t, 150., SITS, 0.);
                for (at, to) in [(0.7, -9.), (1., 8.), (1.3, -5.), (1.6, 0.)] {
                    self.go(P::Shell, t + at, 0.28, to, in_out);
                }
                self.go(P::Y, t + 2., 0.4, 0., soft);
                self.go(P::Body, t + 2., 0.5, 1., soft);
                self.go(P::Stalks, t + 2.35, 0.5, 1., soft);
                self.squash(t + 3.2, 0.6, (0., 1.12, 0.97), in_out);
                self.squash(t + 4., 0.5, (0., 1., 1.), in_out);
                self.look(t + 5.4, 0.3, 1., -0.6);
                self.look(t + 6.3, 0.3, 0., 0.);
                self.blinks.extend([t + 4.7, t + 5.]);
            }
        }
        self.doing = Doing::Arriving(how);
        self.since = t;
        self.beat(t + how.lasts(), Beat::Idle);
    }

    /// The shell alone, faded in at `x`, `y`.
    fn alone(&mut self, t: f64, x: f64, y: f64, fades: f64) {
        self.set(P::Seen, t, 0.);
        self.go(P::Seen, t + fades, 0.12, 1., even);
        self.set(P::X, t, x);
        self.set(P::Y, t, y);
        self.set(P::Body, t, IN);
        self.set(P::Stalks, t, STALKS_IN);
    }

    /// The panel closed: next time it comes again.
    pub fn away(&mut self) {
        *self = Snail { chance: self.chance, last: self.last, ..Snail::new() };
    }

    // ---- from one state to another ----

    /// Nothing planned happens any more; what moves, goes on moving.
    fn leave_off(&mut self, now: f64) {
        for p in &mut self.parts {
            p.drop_planned(now);
            p.tidy(now);
        }
        self.blinks.retain(|b| *b <= now && now < b + BLINK.0 + BLINK.1);
        self.beats.clear();
    }

    /// Standing, from wherever it was, as the next state wants it.
    fn stand(&mut self, now: f64, stalks: f64) {
        let was_in = self.at(P::Body, now) < 0.9 || self.at(P::Stalks, now) < 0.5;
        self.leave_off(now);
        self.go(P::Seen, now, 0.12, 1., even);
        // To the nearest whole turn.
        let shell = (self.at(P::Shell, now) / 360.).round() * 360.;
        self.go(P::Shell, now, 0.8, shell, glance);
        self.go(P::Body, now, 0.5, 1., soft);
        self.go(P::Stalks, now + if was_in { 0.35 } else { 0. }, 0.5, stalks, soft);
        self.go(P::Y, now, 0.5, 0., soft);
        self.squash(now, 0.2, (0., 1., 1.), in_out);
        self.go(P::Smile, now, 0.1, 0., even);
        self.go(P::Leaf, now, 0.5, 0., soft);
        self.go(P::Trail, now, 1.5, 0., even);
    }

    /// What an arrival brought is taken away again (its trail or its
    /// leaf), and what it had planned for the end happens now.
    fn put_away(&mut self, now: f64, start: f64, over: f64, ease: Ease) {
        self.go(P::Seen, now, 0.12, 1., even);
        self.go(P::Smile, now, 0.1, 0., even);
        self.go(P::Trail, now, 0.4, 0., even);
        self.go(P::Leaf, start, over, 0., ease);
        let shell = (self.at(P::Shell, now) / 360.).round() * 360.;
        self.go(P::Shell, now, 0.8, shell, glance);
        self.squash(now, 0.2, (0., 1., 1.), in_out);
    }

    /// Down behind the box, and up again somewhere else.
    fn move_to(&mut self, to: f64, now: f64) {
        self.leave_off(now);
        self.go(P::Stalks, now, 0.25, STALKS_IN, in_out);
        self.go(P::Y, now + 0.15, 0.4, HIDDEN, in_out);
        self.put_away(now, now + 0.15, 0.4, in_out);
        let up = now + 0.6;
        self.set(P::X, up, to);
        self.set(P::Body, up, 1.);
        self.go(P::Y, up, 0.5, 0., soft);
        self.go(P::Stalks, up + 0.1, 0.4, 1., soft);
    }

    /// Whether it stands, or is on its way to, where a row's words are.
    fn covers(&self, a: &Around) -> bool {
        self.parts[P::X as usize].goal() < a.left - 0.5
    }

    fn begin(&mut self, to: Doing, now: f64, a: &Around) {
        let was = std::mem::replace(&mut self.doing, to);
        self.since = now;
        // A new turn, and it's at the far right: from there it has nowhere
        // to walk, and it only faces that way.
        let turn_starts = matches!(to, Doing::Ai(_)) && !matches!(was, Doing::Ai(_));
        let (x, home) = (self.at(P::X, now), a.home());
        let at_end = x > (right_end(a.width) - 2. * STRIDE).max(home + 1.);
        let moves = self.covers(a) || (turn_starts && at_end);
        match to {
            // Never sliding: over a row's words, or backwards.
            _ if moves && self.shown() && was != Doing::Ducked => self.move_to(home, now),
            Doing::Ai(Act::Reading) => self.stand(now, 1.18),
            Doing::Away | Doing::Arriving(_) | Doing::Ducked | Doing::Resting => self.leave_off(now),
            _ => self.stand(now, 1.),
        }
        if moves && self.shown() && was == Doing::Ducked {
            self.set(P::X, now, home);
        }
        if turn_starts {
            self.walked = a.words;
        }
        match to {
            Doing::Ai(Act::Thinking) => {
                self.side = 0;
                self.beats.extend([(now, Beat::Look), (now, Beat::Turn), (now + 1.6, Beat::Blink)]);
            }
            Doing::Ai(Act::Reading) => {
                self.side = 0;
                self.beats.push((now, Beat::Look));
            }
            Doing::Ai(_) => {
                self.look(now, 0.3, 0.8, 0.3);
                self.beats.push((now + 2.5, Beat::Blink));
            }
            Doing::Done => {
                self.look(now, 0.3, 0., 0.);
                self.go(P::Smile, now, 0.1, 1., even);
                self.go(P::Smile, now + 2.4, 0.1, 0., even);
                self.hop(now + 0.2);
                self.beats.push((now + 2.6, Beat::Idle));
            }
            Doing::Idle => {
                self.look(now, 0.3, 0., 0.);
                let wait = 6. + 3. * self.random();
                self.beats.extend([(now + wait, Beat::Blink), (now + LEFT_ALONE, Beat::Rest)]);
            }
            Doing::Ducked => {
                self.go(P::Stalks, now, 0.25, STALKS_IN, in_out);
                self.go(P::Y, now + 0.15, 0.4, HIDDEN, in_out);
                self.put_away(now, now + 0.15, 0.4, in_out);
            }
            Doing::Resting => {
                if !moves {
                    self.go(P::Y, now, 0.5, 0., soft);
                    self.put_away(now, now, 0.5, soft);
                }
                self.look(now, 0.3, -0.8, 0.4);
                self.blinks.extend([now + 0.3, now + 0.7]);
                let t = now + 0.95;
                self.go(P::Stalks, t, 0.4, STALKS_IN, in_out);
                self.go(P::Body, t + 0.3, 0.55, IN, in_out);
                self.go(P::Y, t + 0.3, 0.55, SITS, in_out);
            }
            Doing::Typing | Doing::Away | Doing::Arriving(_) => {}
        }
    }

    // ---- each time it's drawn ----

    fn wanted(&self, a: &Around, free: bool, key: bool) -> Doing {
        let ended = matches!(self.doing, Doing::Ai(_)) && a.ai.is_none();
        match a.ai {
            _ if a.taken || (self.doing == Doing::Ducked && !free) => Doing::Ducked,
            Some(ai) => Doing::Ai(ai),
            None if ended && a.well => Doing::Done,
            None if key && a.caret.is_some() => Doing::Typing,
            // The last letter deleted: awake, and nothing to follow.
            None if key || ended || self.doing == Doing::Ducked => Doing::Idle,
            None => self.doing,
        }
    }

    /// What it does now, from what's around it. `arrival`: how it comes if
    /// it isn't there yet.
    pub fn update(&mut self, now: f64, mut a: Around, arrival: Arrival) {
        a = a.with_room();
        if self.doing == Doing::Away {
            self.last = a;
            self.arrive(arrival, now);
        }
        self.free = if a.taken { None } else { self.free.or(Some(now)) };
        let free = self.free.is_some_and(|f| now >= f + HOLDS);
        let key = a.keys != self.last.keys;
        let to = self.wanted(&a, free, key);
        if to != self.doing {
            let hurry = !matches!((self.doing, to), (Doing::Ai(_), Doing::Ai(_)));
            if hurry || now >= self.since + HOLDS {
                self.begin(to, now, &a);
            } else {
                self.beat(self.since + HOLDS, Beat::Check);
            }
        }
        // A row came under it.
        if self.shown() && self.covers(&a) {
            let on = if matches!(self.doing, Doing::Ai(_)) { self.doing } else { Doing::Idle };
            self.begin(on, now, &a);
        }
        if self.doing == Doing::Ducked && !free && let Some(f) = self.free {
            self.beat(f + HOLDS, Beat::Check);
        }
        if key && self.doing == Doing::Typing {
            for p in [P::LookX, P::LookY] {
                self.parts[p as usize].drop_planned(now);
            }
            self.look(now, 0.3, -1.2 + 2.4 * f64::from(a.caret.unwrap_or(0.5)).clamp(0., 1.), 1.1);
            self.beat(now + KEY_PAUSE, Beat::Up);
        }
        self.last = a;
        self.play_beats(now);
        self.walk(now, &a);
        for p in &mut self.parts {
            p.tidy(now);
        }
        self.blinks.retain(|b| now < b + BLINK.0 + BLINK.1);
    }

    fn play_beats(&mut self, now: f64) {
        while let Some(i) = self.beats.iter().position(|b| b.0 <= now) {
            let (due, beat) = self.beats.remove(i);
            // (The window was hidden: from now on, not all it missed.)
            let t = if now - due > 0.1 { now } else { due };
            match beat {
                Beat::Look => {
                    self.side += 1;
                    let odd = self.side % 2 == 1;
                    if self.doing == Doing::Ai(Act::Thinking) {
                        self.look(t, 0.5, if odd { -0.9 } else { 0.9 }, -1.);
                        self.beat(t + 3., Beat::Look);
                    } else {
                        // (The first only gets it there.)
                        let first = self.side == 1;
                        let down = !odd;
                        self.look(t, if first { 0.3 } else { 0.8 }, -1.2, if down { 0.9 } else { -0.2 });
                        self.beat(t + if first { 0.3 } else { 0.8 }, Beat::Look);
                    }
                }
                Beat::Turn => {
                    let to = self.parts[P::Shell as usize].goal() + 360.;
                    self.go(P::Shell, t, 6.8, to, in_out);
                    self.beat(t + 6.8, Beat::Turn);
                }
                Beat::Blink => {
                    self.blinks.push(t);
                    let wait = if self.doing == Doing::Idle { 6. + 3. * self.random() } else { 2.7 + 0.6 * self.random() };
                    self.beat(t + wait, Beat::Blink);
                }
                Beat::Up => {
                    self.begin(Doing::Idle, t, &{ self.last });
                    self.blinks.push(t + 0.1);
                    // Left alone since the last key, not since now.
                    self.beat(t - KEY_PAUSE + LEFT_ALONE, Beat::Rest);
                }
                Beat::Rest => self.begin(Doing::Resting, t, &{ self.last }),
                Beat::Idle => self.begin(Doing::Idle, t, &{ self.last }),
                Beat::Check => {}
            }
        }
    }

    /// A step to the right while words arrive, up to the end.
    fn walk(&mut self, now: f64, a: &Around) {
        if self.doing != Doing::Ai(Act::Writing) || a.words <= self.walked {
            return;
        }
        let long = |p: P| self.parts[p as usize].moves.back().is_some_and(|m| m.end() > now);
        if long(P::X) || long(P::Y) || long(P::Wide) {
            return;
        }
        let (x, end) = (self.at(P::X, now), right_end(a.width));
        if end - x < 1. {
            return;
        }
        if self.at(P::Trail, now) < 0.02 {
            self.trail_from = x;
        }
        self.walked = a.words;
        // (A last piece too short for a step belongs to the one before.)
        let to = if end - x < 1.4 * STRIDE { end } else { x + STRIDE };
        self.step(now, STEP, to);
    }

    /// When it changes next.
    pub fn next(&self, now: f64) -> Next {
        let blinking = self.blinks.iter().any(|b| *b <= now && now < b + BLINK.0 + BLINK.1);
        let wanders = |i: usize| matches!(self.doing, Doing::Ai(_)) && [P::Shell, P::LookX, P::LookY].iter().any(|p| *p as usize == i);
        let mut busy = self.parts.iter().enumerate().filter(|(_, p)| p.busy(now)).map(|(i, _)| i).peekable();
        if blinking || busy.peek().is_some() {
            return if !blinking && busy.all(wanders) { Next::Slow } else { Next::Frame };
        }
        let parts = self.parts.iter().filter_map(|p| p.next(now));
        let blinks = self.blinks.iter().copied().filter(|b| *b > now);
        parts.chain(blinks).chain(self.beats.iter().map(|b| b.0)).reduce(f64::min).map_or(Next::Never, |t| Next::At(t.max(now + 0.001)))
    }

    /// Under Reduce Motion: which of the four poses, for what's around it.
    pub fn still(&mut self, now: f64, a: Around) -> (Option<Still>, Next) {
        let a = a.with_room();
        let key = a.keys != self.last.keys;
        let ended = self.last.ai.is_some() && a.ai.is_none();
        if key || a.ai.is_some() || ended || !self.came() || a.taken {
            self.since = now;
            self.free = (ended && a.well).then_some(now);
        }
        self.doing = if a.taken { Doing::Ducked } else { Doing::Idle };
        self.last = a;
        let (smiles, rests) = (self.free.map(|f| f + 2.4), self.since + LEFT_ALONE);
        match a.ai {
            _ if a.taken => (None, Next::Never),
            Some(Act::Thinking | Act::Reading) => (Some(Still::Up), Next::Never),
            Some(_) => (Some(Still::Ahead), Next::Never),
            None => match smiles.filter(|s| now < *s) {
                Some(s) => (Some(Still::Smile), Next::At(s)),
                None if now < rests => (Some(Still::Ahead), Next::At(rests)),
                None => (Some(Still::Shell), Next::Never),
            },
        }
    }
}

/// The furthest right it stands.
pub(crate) fn right_end(width: f64) -> f64 {
    (width - MARGIN - SIDE).max(MARGIN)
}

/// The poses that don't move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Still {
    Ahead,
    Up,
    Smile,
    Shell,
}

// ---- how it stands at one moment ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub x: f64,
    pub y: f64,
    pub shell: f64,
    pub body: f64,
    pub stalks: f64,
    pub look: (f64, f64),
    pub squash: (f64, f64, f64),
    pub smile: f64,
    pub open: f64,
    pub seen: f64,
}

impl Still {
    pub fn pose(self) -> Pose {
        let p = Pose { x: HOME, y: 0., shell: 0., body: 1., stalks: 1., look: (0., 0.), squash: (0., 1., 1.), smile: 0., open: 1., seen: 1. };
        match self {
            Still::Ahead => p,
            Still::Up => Pose { look: (0.9, -1.), ..p },
            Still::Smile => Pose { smile: 1., ..p },
            Still::Shell => Pose { y: SITS, body: IN, stalks: STALKS_IN, ..p },
        }
    }
}

impl Snail {
    pub fn pose(&self, t: f64) -> Pose {
        let at = |p| self.at(p, t);
        Pose {
            x: at(P::X),
            y: at(P::Y),
            shell: at(P::Shell),
            body: at(P::Body),
            stalks: at(P::Stalks),
            look: (at(P::LookX), at(P::LookY)),
            squash: (at(P::Lift), at(P::Wide), at(P::Tall)),
            smile: at(P::Smile),
            open: self.open(t),
            seen: at(P::Seen),
        }
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
