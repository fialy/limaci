//! The welcome page's garden: the Limaci snail walks through it, stops now
//! and then to do one of six things, and hides when it is pointed at.
//!
//! Only numbers: `Garden::draw` gives the shapes of one moment, back to
//! front, in points of a stage where the ground's top edge is `GROUND_UP`
//! above the bottom. No GPUI here: `snail_garden_paint` paints them.
//! Same shapes, colours and timings as the draft the owner chose ("Garden walk").

use std::f64::consts::{PI, TAU};

pub type P = (f64, f64);

/// A colour (0xRRGGBB) and how much of it is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink(pub u32, pub f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Flat(Ink),
    /// Even change along a straight line, from one point to the other; beyond them the end colours go on.
    Fade((P, Ink), (P, Ink)),
}

#[derive(Clone, Debug)]
pub enum Shape {
    /// A closed outline, filled (non-zero rule).
    Fill(Vec<P>, Paint),
    /// Round ends and round corners.
    Line { points: Vec<P>, closed: bool, width: f64, ink: Ink },
    Dot(P, f64, Ink),
    /// A soft round light: middle, radius, colour, and how much is there at each part of the radius (`light_pixels`).
    Light(P, f64, u32, &'static [(f64, f64)]),
    /// Left, top, width, height, corner radius.
    Block([f64; 4], f64, Paint),
}

// ---- small sums ----

fn ease(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn mix(a: u32, b: u32, t: f64) -> u32 {
    [16, 8, 0].iter().fold(0, |c, &s| {
        let (p, q) = ((a >> s & 255) as f64, (b >> s & 255) as f64);
        c | (((p + (q - p) * t.clamp(0., 1.)).round() as u32) << s)
    })
}
/// A value from rising stops (at, value).
fn along(stops: &[(f64, f64)], x: f64) -> f64 {
    let i = stops.iter().position(|s| s.0 >= x).unwrap_or(stops.len() - 1);
    if i == 0 { return stops[0].1; }
    let (a, b) = (stops[i - 1], stops[i]);
    a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0)).clamp(0., 1.)
}
fn quad(a: P, b: P, c: P, n: usize) -> Vec<P> {
    (0..=n).map(|i| {
        let t = i as f64 / n as f64;
        let (u, v, w) = ((1. - t) * (1. - t), 2. * t * (1. - t), t * t);
        (u * a.0 + v * b.0 + w * c.0, u * a.1 + v * b.1 + w * c.1)
    }).collect()
}
/// Limaci's curve, r = 1 + k cos t, turned, `side` large, its middle at `c`.
fn limacon(k: f64, side: f64, c: P, turn: f64, n: usize) -> Vec<P> {
    let p: Vec<P> = (0..=n).map(|i| {
        let t = i as f64 / n as f64 * TAU;
        let r = 1. + k * t.cos();
        (r * (t + turn).cos(), r * (t + turn).sin())
    }).collect();
    let f = |g: fn(f64, f64) -> f64, s: f64, q: fn(&P) -> f64| p.iter().map(q).fold(s, g);
    let (a, b) = (f(f64::min, f64::MAX, |q| q.0), f(f64::max, f64::MIN, |q| q.0));
    let (d, e) = (f(f64::min, f64::MAX, |q| q.1), f(f64::max, f64::MIN, |q| q.1));
    let z = side / (b - a).max(e - d);
    p.iter().map(|&(x, y)| ((x - (a + b) / 2.) * z + c.0, (y - (d + e) / 2.) * z + c.1)).collect()
}
/// A `Light` as a picture `n` pixels wide and high: red, green, blue and alpha, the colour not multiplied by the alpha.
pub fn light_pixels(color: u32, stops: &[(f64, f64)], n: usize) -> Vec<u8> {
    let middle = n as f64 / 2.;
    (0..n * n).flat_map(|i| {
        let far = ((i % n) as f64 + 0.5 - middle).hypot((i / n) as f64 + 0.5 - middle) / middle;
        [(color >> 16) as u8, (color >> 8) as u8, color as u8, (along(stops, far) * 255.).round() as u8]
    }).collect()
}
/// What of `shape` lies where dot(p, u) < d.
fn cut(shape: &[P], u: P, d: f64) -> Vec<P> {
    let side = |p: P| p.0 * u.0 + p.1 * u.1 - d;
    let mut out = Vec::new();
    for i in 0..shape.len() {
        let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
        let (s, t) = (side(a), side(b));
        if s <= 0. { out.push(a); }
        if (s <= 0.) != (t <= 0.) {
            let k = s / (s - t);
            out.push((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k));
        }
    }
    out
}
/// The draft's own row of chances for the plants, so that they stand where they stand there.
struct Row(f64);
impl Row {
    fn next(&mut self) -> f64 {
        self.0 = (self.0 * 16807.) % 2147483647.;
        self.0 / 2147483647.
    }
}

// ---- colours ----

struct Look { hi: u32, mid: u32, lo: u32, dk: u32, end: u32, ink: u32, glow: u32, edge: u32, shines: bool }
const GLOW: Look = Look { hi: 0xfdf6fe, mid: 0xe7bae9, lo: 0x944b99, dk: 0x6e3172, end: 0xa867ad, ink: 0x331239, glow: 0xf1bcf7, edge: 0, shines: true };
const PLAIN: Look = Look { hi: 0xfdf6fe, mid: 0xe3aee4, lo: 0x944b99, dk: 0x6e3172, end: 0xa25fa5, ink: 0x331239, glow: 0xf1bcf7, edge: 0x6e3172, shines: false };

struct Sky { sky: [u32; 3], far: u32, mid: u32, near: u32, road: u32, stem: [u32; 2], curl: [u32; 2], front: u32, spark: u32, light: (u32, &'static [(f64, f64)]), snail: Look }
const NIGHT: Sky = Sky { sky: [0x863d94, 0x532363, 0x260e2f], far: 0x5e296c, mid: 0x421b4d, near: 0x1f0b28, road: 0xf1bcf7, stem: [0x763784, 0xb161b9], curl: [0x9c52a8, 0xf1bcf7], front: 0x130618, spark: 0xf9e5fb, light: (0xf1bcf7, &[(0., 0.5), (0.6, 0.1), (1., 0.)]), snail: GLOW };
const DAY: Sky = Sky { sky: [0xfcf5fd, 0xf4ddf5, 0xe6bceb], far: 0xe3b6e7, mid: 0xd091d8, near: 0xb15ebd, road: 0xfdf6fe, stem: [0xbe7ac8, 0x953ea3], curl: [0xc88ed2, 0x953ea3], front: 0x7e3390, spark: 0xffffff, light: (0xffffff, &[(0., 0.95), (0.6, 0.25), (1., 0.)]), snail: PLAIN };

/// The sky's colours, from the top down (what the words stand on).
#[cfg(test)]
pub(crate) fn sky(night: bool) -> [u32; 3] {
    if night { NIGHT.sky } else { DAY.sky }
}

// ---- what it does when it stops ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act { Hide, Stretch, Sniff, Dance, Nap, Wave }
pub const ACTS: [Act; 6] = [Act::Hide, Act::Stretch, Act::Sniff, Act::Dance, Act::Nap, Act::Wave];

/// How it stands `q` seconds into an act: `hide`, `tall`, `dance`, `wave`, `shut` (eyes) and `ahead` 0 to 1, `nod` in degrees (down is plus).
#[derive(Clone, Copy, Default, Debug)]
struct Pose { hide: f64, nod: f64, tall: f64, ahead: f64, dance: f64, wave: f64, beat: f64, shut: f64, nap: f64 }

impl Act {
    pub fn seconds(self) -> f64 {
        match self { Act::Hide => 5.4, Act::Stretch => 4.6, Act::Sniff => 4., Act::Dance => 4.8, Act::Nap => 6.4, Act::Wave => 3.6 }
    }
    fn pose(self, q: f64) -> Pose {
        let hold = |a: f64, b: f64| ease(q / a) - ease((q - self.seconds() + b) / b);
        let none = Pose::default();
        match self {
            Act::Hide => Pose { hide: ease(q / 0.35) - 0.72 * ease((q - 1.7) / 0.5) + 0.72 * ease((q - 3.1) / 0.25) - ease((q - 4.3) / 0.8), ..none },
            Act::Stretch => { let h = hold(0.9, 0.8); Pose { tall: h, nod: -9. * h, ahead: h * (0.5 + 0.5 * ((q - 1.1) * 2.2).sin()), ..none } }
            Act::Sniff => { let h = hold(0.8, 0.7); Pose { nod: h * (30. + 3. * (q * 11.).sin() * ease((q - 0.8) / 0.3)), ahead: h * 0.8, ..none } }
            Act::Dance => Pose { dance: hold(0.6, 0.6), beat: q * TAU * 1.25, ..none },
            Act::Nap => { let h = hold(1.3, 0.5); Pose { nod: h * 17., shut: ease((q - 0.7) / 0.6) - ease((q - 5.7) / 0.25), nap: q, ahead: h * 0.35, ..none } }
            Act::Wave => { let h = hold(0.4, 0.4); Pose { wave: h, beat: q * TAU * 1.7, nod: -4. * h, ..none } }
        }
    }
}

/// Units it walks a second, and the seconds in which it gets going and stops.
const PACE: f64 = 15.;
const RAMP: f64 = 0.8;
/// It walks `FIRST` seconds, then an act, then between the two of `WALKS`, an act, and so on.
const FIRST: f64 = 4.;
const WALKS: (f64, f64) = (5., 10.);

/// One stretch of its life: walking, or an act.
struct Life { at: f64, long: f64, walked: f64, act: Option<Act>, bag: Vec<Act>, dice: u64 }

struct Now { walked: f64, go: f64, pose: Option<Pose>, much: f64 }

impl Life {
    fn chance(&mut self) -> f64 { // xorshift
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Units walked `q` seconds into this walk.
    fn gone(&self, q: f64) -> f64 {
        let up = |x: f64| x.powi(3) - x.powi(4) / 2.;
        let d = ((q - self.long + RAMP) / RAMP).clamp(0., 1.);
        PACE * (RAMP * up((q / RAMP).clamp(0., 1.)) + (q.min(self.long - RAMP) - RAMP).max(0.) + RAMP * (d - up(d)))
    }
    fn next(&mut self) {
        self.at += self.long;
        if self.act.take().is_some() {
            self.long = WALKS.0 + self.chance() * (WALKS.1 - WALKS.0);
        } else {
            self.walked += self.gone(self.long);
            // All six once, in a new order, before any comes again.
            if self.bag.is_empty() {
                self.bag = ACTS.to_vec();
                for i in (1..6).rev() { let j = (self.chance() * (i + 1) as f64) as usize; self.bag.swap(i, j); }
            }
            self.act = self.bag.pop();
            self.long = self.act.map_or(0., Act::seconds);
        }
    }
    fn now(&mut self, t: f64) -> Now {
        while self.at + self.long <= t { self.next(); }
        let q = t - self.at;
        match self.act {
            Some(act) => Now { walked: self.walked, go: 0., pose: Some(act.pose(q)), much: (q / 0.4).min((self.long - q) / 0.4).min(1.) },
            None => Now { walked: self.walked + self.gone(q), go: ease(q / RAMP) * (1. - ease((q - self.long + RAMP) / RAMP)), pose: None, much: 0. },
        }
    }
}

// ---- it is shy ----

#[derive(Clone, Copy, PartialEq)]
enum Shy { Out, Hid, Peek }

// ---- its drawing: 100 wide, the ground at y 86 ----

const BODY: [[P; 3]; 7] = [
    [(10., 75.5), (20., 76.), (38., 76.)], [(55., 76.), (60., 70.), (61.5, 56.)], [(63., 41.), (69., 34.), (79., 34.)], [(90., 34.), (94.5, 42.), (93.5, 52.)],
    [(91.5, 73.), (80., 86.), (58., 86.)], [(42., 86.), (28., 86.), (14., 86.)], [(11.5, 86.), (10., 85.5), (10., 84.)],
];
const SHELL: P = (38., 53.);
/// Where the shell shines from, and how far.
const SHINE: (P, f64) = ((38., 66.), 42.);
/// Units in one step.
const STRIDE: f64 = 13.;
/// Seconds: a whole round of looking, when it turns ahead, when it turns back to you.
const LOOKS: (f64, f64, f64) = (7.5, 2., 5.5);

struct Snail { body: Vec<P>, shell: Vec<P>, inner: Vec<P>, rings: Vec<(f64, Vec<P>)>, shine: Vec<Vec<P>> }

impl Snail {
    fn new() -> Self {
        let mut body = Vec::new();
        let mut a = (10., 84.);
        for [b, c, d] in BODY {
            for i in 0..18 {
                let t = i as f64 / 18.;
                let u = 1. - t;
                let f = |a: f64, b: f64, c: f64, d: f64| u.powi(3) * a + 3. * u * u * t * b + 3. * u * t * t * c + t.powi(3) * d;
                body.push((f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1)));
            }
            a = d;
        }
        let turn = -100. * PI / 180.;
        let shell = limacon(2.3, 56.7, SHELL, turn, 120);
        let rings = (1..=6).map(|i| {
            let f = i as f64 / 7.;
            let z = 0.96 - 0.5 * (1. - f);
            (f, limacon(1.02 + f * 1.28, 56.7, SHELL, turn, 120).into_iter().map(|(x, y)| ((x - 38.) * z + 38. - (1. - f) * 1.5, (y - 53.) * z + 53. + (1. - f) * 11.)).collect())
        }).collect();
        // The shell's light, as rings inside each other: a circle round `SHINE` where the shell is, else the shell's
        // edge. Each goes in under the next one only, so that all of it fades evenly while the page leaves.
        let reach: Vec<(P, f64)> = (0..120).map(|i| {
            let (s, c) = (i as f64 / 120. * TAU).sin_cos();
            let far = shell.windows(2).filter_map(|w| {
                let (p, e) = ((w[0].0 - SHINE.0.0, w[0].1 - SHINE.0.1), (w[1].0 - w[0].0, w[1].1 - w[0].1));
                let d = c * e.1 - s * e.0;
                let (r, k) = ((p.0 * e.1 - p.1 * e.0) / d, (p.0 * s - p.1 * c) / d);
                (d != 0. && r > 0. && (0. ..=1.).contains(&k)).then_some(r)
            }).fold(0., f64::max);
            ((c, s), far)
        }).collect();
        let round = |i: usize| -> Vec<P> {
            let r = SHINE.1 * i as f64 / SHADES as f64;
            reach.iter().map(|&((c, s), far)| (SHINE.0.0 + c * r.min(far), SHINE.0.1 + s * r.min(far))).collect()
        };
        let shine = (0..SHADES).rev().map(|i| {
            let mut ring = round(i + 1);
            if i > 1 {
                // Round the outside, then back round the hole.
                let hole = round(i - 1);
                ring.extend([ring[0], hole[0]]);
                ring.extend(hole.into_iter().rev());
            }
            ring
        }).collect();
        Snail { inner: shell[40..81].to_vec(), body, shell, rings, shine }
    }

    /// The snail standing on `at`, `size` times its drawing. `walked`: units so far. `go`: 0 standing, 1 walking. `t`: the page's clock.
    #[allow(clippy::too_many_arguments)]
    fn draw(&self, out: &mut Vec<Shape>, c: &Look, at: P, size: f64, walked: f64, t: f64, go: f64, pose: Option<Pose>, much: f64, shy: f64) {
        let to = |p: P| (at.0 + (p.0 - 50.) * size, at.1 + (p.1 - 86.) * size);
        let act = pose.unwrap_or_default();
        let free = 1. - shy;
        let (nod, tall, dance, wave, asleep, beat) = (act.nod * free, act.tall * free, act.dance * free, act.wave * free, act.shut * free, act.beat);
        let hide = act.hide.max(shy);

        // The head reaches forward while the tail holds, then the tail follows, so the foot never slides.
        let steps = walked / STRIDE;
        let (n, f) = (steps.floor(), steps - steps.floor());
        let head = (n + ease(f / 0.6) - steps) * STRIDE * go;
        let tail = (n + ease((f - 0.4) / 0.6) - steps) * STRIDE * go;
        let long = (head - tail) / STRIDE;

        // A point of the drawing where it is now. `w`: how much it belongs to the head.
        let bend = |x: f64, y: f64, w: Option<f64>| -> P {
            let w = w.unwrap_or_else(|| ease((x - 54.) / 20.) * ease((87. - y) / 24.));
            let (mut x, mut y) = (x, y);
            if w > 0. {
                let (s, k) = (nod * w * PI / 180.).sin_cos();
                let (dx, dy) = (x - 63., (y - 82.) * (1. + 0.22 * tall * w));
                let nx = 63. + dx * k - dy * s + dance * w * (2.5 + 3. * beat.sin());
                let ny = 82. + dx * s + dy * k - 2. * dance * w * beat.sin().abs();
                x = nx + (46. - nx) * hide * w * 0.8;
                y = ny + (72. - ny) * hide * w * 0.62;
            }
            x -= (x - 60.).max(0.) * hide * 0.75;
            (x + tail + (head - tail) * ease((x - 8.) / 84.), 86. - (86. - y) * (1.03 - 0.09 * long))
        };
        let body: Vec<P> = self.body.iter().map(|&(x, y)| {
            let low = ((y - 80.) / 6.).clamp(0., 1.);
            let wave = (TAU * (x / 24. - 2. * steps)).sin().max(0.) * ease((x - 10.) / 10.) * ease((88. - x) / 14.);
            to(bend(x, y - low * go * 1.7 * wave, None))
        }).collect();

        let line = |out: &mut Vec<Shape>, points: Vec<P>, closed, width: f64, ink| out.push(Shape::Line { points, closed, width: width * size, ink });
        if c.shines {
            for w in [14., 10.5, 7.2, 4.2, 1.7] { line(out, body.clone(), true, w, Ink(c.glow, 0.07)); }
        } else {
            line(out, body.clone(), true, 2.2, Ink(c.edge, 1.));
        }

        // Looks at you, then ahead, then at you again.
        let round = t % LOOKS.0;
        let look = ease((round - LOOKS.1) / 0.5) - ease((round - LOOKS.2) / 0.5);
        let ahead = (look + (act.ahead - look) * much) * free;
        let yaw = 0.74 * ahead;

        // Feelers.
        let droop = 9. * asleep;
        let sway = |late: f64| (t * 1.9 + late).sin() * 1.5 - (long - 0.43) * 5. * go;
        let (s1, s2) = (sway(0.), sway(1.1));
        let all = Some(1.);
        let feelers = [
            [bend(74., 36., all), bend(72. + ahead, 27. + droop * 0.3, all), bend(67.3 + 3.2 * ahead + s1 - 0.4 * droop, 21.8 + s1.abs() * 0.2 + droop, all)],
            [bend(84.5, 36., all), bend(86.5 + ahead + 2. * wave, 27., all), bend(90.8 + 1.8 * ahead + s2 + wave * (3. + 9. * beat.sin()) + 0.3 * droop, 22.2 + s2.abs() * 0.2 + droop + wave * 1.5 * beat.sin().abs(), all)],
        ];
        let stalk = |a: &[P; 3]| quad(to(a[0]), to(a[1]), to(a[2]), 12);
        if !c.shines { for a in &feelers { line(out, stalk(a), false, 5.6, Ink(c.edge, 1.)); } }
        for a in &feelers { line(out, stalk(a), false, 3.6, Ink(c.mid, 1.)); }
        for a in &feelers {
            if !c.shines { out.push(Shape::Dot(to(a[2]), 4.1 * size, Ink(c.edge, 1.))); }
            out.push(Shape::Dot(to(a[2]), if c.shines { 3.6 } else { 3.1 } * size, Ink(c.hi, 1.)));
        }

        // Body: white at the top, `mid` at 45 %, `end` at the foot. Two fades, as one has two colours. They
        // hardly overlap, so that no edge shows between them while the page fades.
        let (a, b) = ((60., 34.), (45., 88.));
        let m = (a.0 + (b.0 - a.0) * 0.45, a.1 + (b.1 - a.1) * 0.45);
        let (a, b, m) = (to(a), to(b), to(m));
        let u = (b.0 - a.0, b.1 - a.1);
        let half = m.0 * u.0 + m.1 * u.1;
        let over = 0.4 * u.0.hypot(u.1);
        out.push(Shape::Fill(cut(&body, (-u.0, -u.1), over - half), Paint::Fade((m, Ink(c.mid, 1.)), (b, Ink(c.end, 1.)))));
        out.push(Shape::Fill(cut(&body, u, half), Paint::Fade((a, Ink(0xffffff, 1.)), (m, Ink(c.mid, 1.)))));

        // Face, as on a ball: turned by `yaw`, the far eye gets narrow near the edge of the head.
        let middle = bend(80.5, 48., all);
        let (fs, fk) = (nod * PI / 180.).sin_cos();
        let small = 1. - 0.25 * hide;
        let face = |x: f64, y: f64| { let (x, y) = ((x - 80.5) * small, (y - 48.) * small); to((middle.0 + x * fk - y * fs, middle.1 + x * fs + y * fk)) };
        let across = |a: f64| (80.5 - 0.8 * ahead + 13.5 * (yaw + a).sin(), (yaw + a).cos() / a.cos());
        // It blinks now and then, and each time it turns its head.
        let near = |x: f64, at: f64| (x - at).abs() / 0.09;
        let open = near(t % 4.3, 4.2).min(near(round, LOOKS.1 + 0.25)).min(near(round, LOOKS.2 + 0.25)).min(1. - asleep).clamp(0.14, 1.);
        let lids = ((asleep - 0.8) / 0.15).clamp(0., 1.);
        for side in [-0.379, 0.379] {
            let (x, w) = across(side);
            if lids < 1. {
                let eye = (0..32).map(|i| (i as f64 / 32. * TAU).sin_cos()).map(|(s, k)| face(x + 2.5 * w * k, 48. + 3.375 * open * s)).collect();
                out.push(Shape::Fill(eye, Paint::Flat(Ink(c.ink, 1. - lids))));
            }
            if lids > 0. { line(out, quad(face(x - 2.8 * w, 48.), face(x, 51.), face(x + 2.8 * w, 48.), 10), false, 1.5 * small, Ink(c.ink, lids)); }
        }
        let (l, r) = (across(-0.156).0, across(0.156).0);
        line(out, quad(face(l, 52.75), face((l + r) / 2. + 0.5 * ahead, 56.), face(r, 52.75), 10), false, 1.5 * small, Ink(c.ink, 1.));

        // Shell: rocks with the step, breathes in a nap.
        let base = bend(38., 77., None);
        let rock = 3.2 * (TAU * (f - 0.12)).sin() * go + (t * 1.3).sin() * 0.5 - 7. * dance * beat.sin();
        let (s, k) = (rock * PI / 180.).sin_cos();
        let tall = 1. + 0.02 * asleep * (act.nap * 2.6).sin() - 0.05 * hide;
        let on = |&(x, y): &P| { let (x, y) = (x - 38., (y - 77.) * tall - 0.8 * long * go); to((base.0 + x * k - y * s, base.1 + x * s + y * k)) };
        let put = |p: &[P]| p.iter().map(on).collect::<Vec<P>>();
        let shell = put(&self.shell);
        if c.shines {
            out.push(Shape::Light(on(&SHELL), 44.2 * size, c.glow, &[(0.6, 0.55), (0.72, 0.27), (0.86, 0.08), (1., 0.)]));
        } else {
            line(out, shell.clone(), true, 6.2, Ink(c.edge, 1.));
        }
        for (i, p) in self.shine.iter().enumerate() {
            let q = (SHADES as f64 - i as f64 - 0.5) / SHADES as f64;
            let ink = if q < 0.3 { mix(c.hi, c.glow, q / 0.3) } else if q < 0.7 { mix(c.glow, c.lo, (q - 0.3) / 0.4) } else { mix(c.lo, c.dk, (q - 0.7) / 0.3) };
            out.push(Shape::Fill(put(p), Paint::Flat(Ink(ink, 1.))));
        }
        for (i, (f, p)) in self.rings.iter().enumerate() {
            // While it dances a light runs outwards over the rings.
            let lit = dance * (beat - i as f64 * 0.75).cos().max(0.).powi(2);
            let p = put(p);
            out.push(Shape::Fill(p.clone(), Paint::Flat(Ink(c.glow, 0.09 + 0.3 * lit))));
            line(out, p, true, 0.7 + 0.6 * f, Ink(c.hi, 0.25 + 0.35 * f + 0.4 * lit));
        }
        out.push(Shape::Fill(put(&self.inner), Paint::Flat(Ink(c.hi, 0.75))));
        line(out, shell, true, 4., Ink(0xffffff, 1.));

        // Two z's rise from it while it sleeps.
        if asleep > 0. {
            let from = bend(92., 30., all);
            for i in 0..2 {
                let k = (act.nap * 0.42 + i as f64 * 0.5) % 1.;
                let (x, y, z) = (from.0 + 3. + 9. * k + 2. * (k * 7.).sin(), from.1 - 2. - 22. * k, 0.6 + 0.6 * k);
                let points = [(0.9, -5.1), (4.9, -5.1), (0.9, -0.8), (5.1, -0.8)].map(|(a, b)| to((x + a * z, y + b * z))).to_vec();
                let ink = Ink(if c.shines { c.glow } else { c.edge }, asleep * (k * 4.).min((1. - k) * 3.).min(1.));
                line(out, points, false, 1.5 * z, ink);
            }
        }
    }
}
/// The room of the snail that stands still: its drawing with a little air, the feelers' tips at the top.
pub const STILL: (f64, f64) = (96., 74.);

/// The snail alone, once: standing, its face to you. In a box `STILL` big, its left top at 0, 0.
pub fn still(night: bool) -> Vec<Shape> {
    let mut out = Vec::new();
    let c = if night { &NIGHT.snail } else { &DAY.snail };
    // (Second 1 of its round: it looks at you, its eyes open.)
    Snail::new().draw(&mut out, c, (50. - 4., 86. - 14.), 1., 0., 1., 0., None, 0., 0.);
    out
}

/// Steps in the shell's light.
const SHADES: usize = 32;

// ---- the garden ----

/// The snail's size, and the stage from the ground's top edge to the bottom.
pub const SIZE: f64 = 2.3;
pub const GROUND_UP: f64 = 74.;
/// The plants come again after this many points.
const LAP: f64 = 1600.;

/// A plant from the ground up: foot, tip, the bend of its stem, and its curl.
struct Plant { x: f64, stem: Vec<P>, curl: Vec<P>, wide: f64 }

/// `y` is from the ground's top edge, down is plus.
fn row(r: &mut Row, count: usize, y: f64, h: f64, curl: f64, wide: f64) -> Vec<Plant> {
    (0..count).map(|i| {
        let x = (i as f64 + 0.2 + r.next() * 0.6) * LAP / count as f64;
        let h = h * (0.6 + r.next() * 0.7);
        let c = curl * (0.7 + r.next() * 0.5);
        let lean = (r.next() - 0.5) * h * 0.3;
        let m = if r.next() < 0.5 { 1. } else { -1. };
        let tip = (x + lean, y - h);
        Plant { x, wide, stem: quad((x, y + 6.), (x - lean * 0.4, y - h * 0.5), (tip.0 - m * c * 0.75, tip.1 + c * 0.35), 12), curl: limacon(2.3, c * 2., tip, (-90. + m * 14.) * PI / 180., 60) }
    }).collect()
}

pub struct Garden {
    snail: Snail,
    life: Life,
    back: Vec<Plant>,
    near: Vec<Plant>,
    front: Vec<Plant>,
    grass: Vec<[P; 3]>,
    stones: Vec<[f64; 4]>,
    sparks: Vec<[f64; 4]>,
    /// The page's clock at the last frame, and the snail's own, which stands still while it hides from you.
    last: f64,
    clock: f64,
    shy: Shy,
    shy_since: f64,
    hidden: f64,
    rate: f64,
}

impl Garden {
    /// `dice`: any number but 0; another one gives another order of acts.
    pub fn new(dice: u64) -> Self {
        let mut r = Row(7.);
        let s = SIZE;
        let grass = (0..47).map(|i| {
            let a = i as f64 * 34. + r.next() * 20.;
            let h = (5. + r.next() * 11.) * s / 2.;
            let by = (a + (r.next() - 0.5) * 8., 2. - h * 0.6);
            [(a, 2.), by, (a + (r.next() - 0.5) * 14., 2. - h)]
        }).collect();
        let back = row(&mut r, 9, -4. * s, 42. * s, 8. * s, 1.7 * s);
        let near = row(&mut r, 5, 0., 34. * s, 7.5 * s, 1.9 * s);
        let stones = (0..18).map(|_| [20. + r.next() * (LAP - 40.), 12. + r.next() * (GROUND_UP - 16.), 6. + r.next() * 12., 2. + r.next() * 2.]).collect();
        // Across 0 to 1, down 0 to 1 of the sky, radius, and when in its round.
        let sparks = (0..16).map(|_| [r.next(), r.next() * 0.95, 1.2 + r.next() * 2., r.next() * 7.]).collect();
        let front = row(&mut r, 3, GROUND_UP + 14., 40. * s, 11. * s, 3.4 * s);
        let life = Life { at: 0., long: FIRST, walked: 0., act: None, bag: Vec::new(), dice: dice.max(1) };
        Garden { snail: Snail::new(), life, back, near, front, grass, stones, sparks, last: 0., clock: 0., shy: Shy::Out, shy_since: 0., hidden: 0., rate: 1. }
    }

    /// One moment. `w`, `h`: the window in stage points (its size over the stage's scale). `secs`: the page's clock.
    /// `pointer` in stage points from the window's top left, `None` when it's elsewhere. `still`: Reduce Motion.
    pub fn draw(&mut self, w: f64, h: f64, secs: f64, pointer: Option<P>, night: bool, still: bool) -> Vec<Shape> {
        let c = if night { &NIGHT } else { &DAY };
        let ground = h - GROUND_UP;
        let x = w / 2.;
        let s = SIZE;
        // Under Reduce Motion it stands in its first place and looks at you.
        let (t, now) = if still {
            (1., Now { walked: 0., go: 0., pose: None, much: 0. })
        } else {
            self.be_shy(secs, pointer.map(|p| ((p.0 - x) / s + 50., (p.1 - ground) / s + 86.)));
            (secs, self.life.now(self.clock))
        };
        let (shy, go) = if still { (0., 0.) } else { (self.hidden, now.go * self.rate) };
        let px = now.walked * s;

        let mut out = Vec::with_capacity(256);
        let down = |y0: f64, a: u32, y1: f64, b: u32| Paint::Fade(((0., y0), Ink(a, 1.)), ((0., y1), Ink(b, 1.)));
        let half = h * 0.55;
        out.push(Shape::Block([0., 0., w, half], 0., down(0., c.sky[0], half, c.sky[1])));
        out.push(Shape::Block([0., half, w, h - half], 0., down(half, c.sky[1], h, c.sky[2])));
        out.push(Shape::Light((x, ground - 45. * s), 150. * s, c.light.0, c.light.1));

        // Each layer goes by at its own part of the pace.
        let hill = |y: f64, a: f64, k: f64, p: f64, by: f64, fill: u32| {
            let from = px * by;
            let top = (0..=(w / 20.).ceil() as usize + 1).map(|i| {
                let i = (from / 20.).floor() * 20. + i as f64 * 20.;
                (i - from, ground + y - a * (i / LAP * TAU * k + p).sin() - a * 0.4 * (i / LAP * TAU * (k + 2.) + p * 2.).sin())
            });
            let mut points: Vec<P> = top.collect();
            points.extend([(w + 40., h), (-20., h)]);
            Shape::Fill(points, Paint::Flat(Ink(fill, 1.)))
        };
        // Where something at `x` of a lap shows, `room` points around it.
        let shows = |at: f64, by: f64, room: f64| {
            let first = (at - px * by + room).rem_euclid(LAP) - room;
            (0..).map(move |n| first + n as f64 * LAP).take_while(move |&q| q < w + room)
        };
        let plants = |out: &mut Vec<Shape>, row: &[Plant], by: f64, stem: u32, curl: u32| {
            for p in row {
                for q in shows(p.x, by, 90.) {
                    let put = |v: &[P]| v.iter().map(|a| (a.0 - p.x + q, a.1 + ground)).collect::<Vec<P>>();
                    out.push(Shape::Line { points: put(&p.stem), closed: false, width: p.wide, ink: Ink(stem, 1.) });
                    out.push(Shape::Fill(put(&p.curl), Paint::Flat(Ink(curl, 0.16))));
                    out.push(Shape::Line { points: put(&p.curl), closed: true, width: p.wide, ink: Ink(curl, 1.) });
                }
            }
        };
        out.push(hill(-28. * s, 9. * s, 2., 1., 0.12, c.far));
        plants(&mut out, &self.back, 0.38, c.stem[0], c.curl[0]);
        out.push(hill(-6. * s, 4. * s, 3., 2., 0.38, c.mid));
        plants(&mut out, &self.near, 1., c.stem[1], c.curl[1]);
        for g in &self.grass {
            for q in shows(g[0].0, 1., 20.) {
                let v = g.map(|a| (a.0 - g[0].0 + q, a.1 + ground));
                out.push(Shape::Line { points: quad(v[0], v[1], v[2], 6), closed: false, width: 2., ink: Ink(c.stem[1], 1.) });
            }
        }
        out.push(Shape::Block([0., ground, w, h - ground], 0., Paint::Flat(Ink(c.near, 1.))));
        for &[a, y, rx, ry] in &self.stones {
            for q in shows(a, 1., 20.) {
                let points = (0..24).map(|i| (i as f64 / 24. * TAU).sin_cos()).map(|(m, k)| (q + rx * k, ground + y + ry * m)).collect();
                out.push(Shape::Fill(points, Paint::Flat(Ink(c.mid, 0.7))));
            }
        }
        // Its shiny trail.
        let trail = Paint::Fade(((x - 200. * s, 0.), Ink(c.road, 0.)), ((x, 0.), Ink(c.road, 0.9)));
        out.push(Shape::Block([x - 200. * s, ground - 1.2 * s, 200. * s, 2.2 * s], 1.1 * s, trail));

        self.snail.draw(&mut out, &c.snail, (x, ground), s, now.walked, t, go, now.pose, now.much, shy);

        for &[a, b, r, q] in &self.sparks {
            let at = ((a * w - px * 0.25 + (t * 0.5 + q).sin() * 14.).rem_euclid(w), b * ground + (t * 0.7 + q * 2.).sin() * 10.);
            out.push(Shape::Dot(at, r, Ink(c.spark, 0.35 + 0.35 * (t * 1.1 + q).sin())));
        }
        plants(&mut out, &self.front, 1.7, c.front, c.front);
        out
    }

    /// The pointer on it sends it into its shell. It peeks once the pointer is far, comes out, and goes on where it was.
    /// `pointer` in the snail's own units.
    fn be_shy(&mut self, t: f64, pointer: Option<P>) {
        let far = pointer.map_or(9., |p| ((p.0 - 50.) / 50.).hypot((p.1 - 54.) / 40.));
        let (dt, q) = ((t - self.last).max(0.), t - self.shy_since);
        self.last = t;
        let was = self.shy;
        self.shy = match was {
            _ if far < 1. => Shy::Hid,
            Shy::Hid if far > 1.7 && q > 0.9 => Shy::Peek,
            Shy::Peek if q > 1.8 => Shy::Out,
            _ => was,
        };
        if self.shy != was { self.shy_since = t; }
        let to = |a: f64, b: f64, k: f64| if (b - a).abs() < 0.004 { b } else { a + (b - a) * (1. - (-dt.min(0.1) * k).exp()) };
        let (goal, k) = match self.shy { Shy::Hid => (1., 14.), Shy::Peek => (0.28, 5.), Shy::Out => (0., 5.) };
        self.hidden = to(self.hidden, goal, k);
        let out = self.shy == Shy::Out;
        self.rate = to(self.rate, if out && self.hidden < 0.08 { 1. } else { 0. }, if out { 4. } else { 12. });
        self.clock += dt * self.rate;
    }

    /// It stops walking and does `act` next.
    #[cfg(test)]
    pub fn act(&mut self, act: Act) {
        self.life.now(self.clock);
        self.life.bag.push(act);
        if self.life.act.is_none() { self.life.long = self.life.long.min((RAMP * 2.).max(self.clock - self.life.at + RAMP)); }
    }

    /// Units it has walked.
    #[cfg(test)]
    pub fn walked(&mut self) -> f64 {
        self.life.now(self.clock).walked
    }

    /// In its shell, or nearly.
    #[cfg(test)]
    pub fn hides(&self) -> bool {
        self.hidden > 0.9
    }

    #[cfg(test)]
    pub fn acting(&self) -> Option<Act> { self.life.act }
}

#[cfg(test)]
#[path = "snail_garden_tests.rs"]
mod tests;
