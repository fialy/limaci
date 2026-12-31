//! The composer's microphone (the owner, 2026-12-30): a press turns Live on,
//! another turns it off. In Live it's red while it listens, with bars that
//! follow the voice. While the AI thinks (three dots) or answers (a slow
//! wave) it has Send's colours (`Look`); the microphone is open then too.
//! With no AI chosen, or in a quiz, it writes down what's said, as
//! `composer_mic` has it; Whisper's last words come seconds after it's
//! off, and it has the dots until they're in.
//!
//! **How it moves.** All of it moves in the scene, as `line_mark` does: the
//! dots and the wave never render the window again. The bars change with
//! the microphone's level, so the window is rendered when one has changed
//! (at most ten times a second, and never in a quiet room); the way there
//! is the scene's. Under Reduce Motion the bars and the dots are still.

use crate::ai_mark::LiveSign;
use crate::app::{Provider, Workspace};
use crate::design::tooltip::Tipped as _;
use crate::design::{Pointer as _, color, motion};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// How long a press doesn't turn the microphone on, after Stop or Send
/// went and it moved to where they were.
pub(crate) const GUARD: Duration = Duration::from_millis(500);

/// The bars: how wide, how far apart, and the tallest.
const WIDE: f32 = 2.;
const APART: f32 = 2.;
const TALL: f32 = 16.;
/// With no sound to show, and under Reduce Motion.
const STILL: [f32; 5] = [4., 9., 15., 7., 11.];
/// How much of the sound each shows, and which reading (0: the newest).
const SHARE: [(f32, usize); 5] = [(0.5, 2), (0.8, 1), (1., 0), (0.72, 1), (0.55, 2)];
const LEAST: f32 = 3.;
const MORE: f32 = 13.;
/// The scene eases to a new height in this long (most of it in the first
/// 100 ms, when the next reading comes).
const EASE: Duration = Duration::from_millis(500);
/// Then they're drawn still, before the scene would begin again.
const SETTLED: Duration = Duration::from_millis(400);

/// The dots, and the wave.
const DOT: f32 = 4.;
const DOT_FAINT: f32 = 0.35;
const DOT_LATER: f32 = 0.3;
const ROUND: f32 = 1.8;
const WAVE: (f32, f32) = (9., 3.);
/// How far each bar is behind the one before it, in the wave.
const WAVE_LATER: f32 = 0.9 / std::f32::consts::TAU * ROUND;
const FPS: f32 = 60.;

/// What the button holds between two draws.
#[derive(Default)]
pub(crate) struct LiveSound {
    /// The last three readings, newest first: 0 quiet, 1 loud.
    near: [f32; 3],
    /// The bars' way from one height to the next, since when.
    way: Option<([f32; 5], [f32; 5], Instant)>,
    /// The heights when there's no way.
    now: Option<[f32; 5]>,
    /// The state shown, since when.
    sign: Cell<Option<(LiveSign, Instant)>>,
    /// How many buttons stood after the microphone, and when one went.
    after: Cell<(usize, Option<Instant>)>,
    /// The state's words in the field (`mic_words_in_field`).
    said: Option<&'static str>,
}

/// How far along `EaseOutQuint` is (the scene's, `Easing`).
fn eased(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(5)
}

impl LiveSound {
    /// The microphone's sound now (`None`: it can't say). Whether the bars
    /// are to be drawn again.
    pub fn hear(&mut self, now: Instant, loud: Option<f32>) -> bool {
        let to = match loud {
            Some(l) => {
                self.near = [l.clamp(0., 1.), self.near[0], self.near[1]];
                // To half a point: less can't be seen, and draws nothing.
                SHARE.map(|(share, at)| ((LEAST + MORE * self.near[at] * share) * 2.).round() / 2.)
            }
            None => {
                self.near = [0.; 3];
                STILL
            }
        };
        let aim = self.way.map(|w| w.1).or(self.now).unwrap_or(STILL);
        if to != aim {
            self.way = Some((self.heights(now), to, now));
            return true;
        }
        if self.way.is_some_and(|w| now.saturating_duration_since(w.2) >= SETTLED) {
            self.way = None;
            self.now = Some(to);
            return true;
        }
        false
    }

    /// The bars' heights at `now`.
    fn heights(&self, now: Instant) -> [f32; 5] {
        match self.way {
            Some((from, to, at)) => {
                let t = eased(now.saturating_duration_since(at).as_secs_f32() / EASE.as_secs_f32());
                std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t)
            }
            None => self.now.unwrap_or(STILL),
        }
    }

    /// Live is off, or listens anew.
    pub fn quiet(&mut self) {
        (self.near, self.way, self.now) = Default::default();
    }

    /// `n` buttons stand after the microphone now: with fewer than before,
    /// it has moved under a pointer that was on one of them.
    fn beside(&self, n: usize, now: Instant) {
        let (was, went) = self.after.get();
        self.after.set((n, if n < was { Some(now) } else { went }));
    }

    /// A press now may have been meant for the button that just went.
    fn guarded(&self, now: Instant) -> bool {
        self.after.get().1.is_some_and(|at| now.saturating_duration_since(at) < GUARD)
    }

    /// Since when `sign` is shown.
    fn since(&self, sign: LiveSign, now: Instant) -> Instant {
        match self.sign.get() {
            Some((was, at)) if was == sign => at,
            _ => {
                self.sign.set(Some((sign, now)));
                now
            }
        }
    }
}

/// Whether Live can talk with `p`.
pub(crate) fn can_do_live(p: Provider) -> bool {
    p != Provider::Nobody
}

/// What stands after the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct After {
    /// Stop; `true`: quiet, with Send beside it.
    pub stop: Option<bool>,
    /// Send; `false`: dimmed.
    pub send: Option<bool>,
}

/// What stands after it now.
pub(crate) fn after(ws: &Workspace, cx: &App) -> After {
    let field = ws.agent_text(cx);
    let words = !field.trim().is_empty();
    let c = ws.chat.read(cx);
    if ws.live_on {
        // The microphone turns Live off and its answer with it; only a typed
        // question's answer has a Stop of its own.
        let own = c.running.is_some() && !c.live_run();
        // The words it hears go by themselves, but not with "When I press
        // Send"; and he can be done before the quiet says so.
        let by_hand = matches!(ws.live_pause, crate::live_pause::Pause::OnlyOnSend | crate::live_pause::Pause::WhenDone);
        let send = words && (by_hand || !ws.live_said.1.only_heard(&field));
        return After { stop: own.then_some(send), send: send.then_some(true) };
    }
    let as_before = c.provider == Provider::Nobody || c.quiz.is_some();
    if c.agent_streaming {
        // Sent now, it waits for its turn (`waiting`).
        let waits = words && c.quiz.is_none();
        return After { stop: Some(waits), send: waits.then_some(true) };
    }
    let recording = ws.dictation.is_some();
    After { stop: None, send: (as_before || recording || words).then_some(words || (recording && !as_before)) }
}

impl Workspace {
    /// A press on the microphone. Nothing but this, the title row's button
    /// and their shortcut turns Live on.
    pub(crate) fn press_mic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.live_on || self.dictation.is_some();
        if !on && self.live_sound.guarded(cx.background_executor().now()) {
            return;
        }
        let (live, quiz) = {
            let c = self.chat.read(cx);
            (can_do_live(c.provider), c.quiz.is_some())
        };
        // Live in another window listens already: `toggle_dictation` says so.
        if self.live_on || (live && !quiz && self.dictation.is_none() && !self.any_live(cx)) {
            self.toggle_live(window, cx);
        } else {
            self.toggle_dictation(cx);
        }
    }

    /// The microphone's level, every 100 ms while Live is on (`live_tick`):
    /// the bars follow it while it listens.
    pub(crate) fn live_level(&mut self, now: Instant, level: Option<f32>, cx: &mut Context<Self>) {
        let listens = crate::ai_mark::live_sign(self.live_on, self.chat.read(cx)) == Some(LiveSign::Listening);
        if !listens || !self.agent_open || motion::ai_panel_still(cx) {
            self.live_sound.quiet();
            return;
        }
        let loud = level.map(|db| self.live_utterance.loudness(db));
        if self.live_sound.hear(now, loud) {
            cx.notify();
        }
    }

    /// The words said last are still being written down, the microphone
    /// off already (Whisper, or Apple's older recognizer).
    pub(crate) fn writes_last_words(&self) -> bool {
        self.dictation.is_none() && self.dictations.slow && self.dictations.waiting()
    }

    /// What the empty field says while its microphone is on, in Live or
    /// writing down what's said: "Listening\u{2026}".
    pub(crate) fn field_says(&self, cx: &App) -> Option<&'static str> {
        match crate::ai_mark::live_sign(self.live_on, self.chat.read(cx)) {
            Some(sign) => Some(sign.words()),
            None if self.dictation.is_some() => Some(LiveSign::Listening.words()),
            None => self.writes_last_words().then_some("Writing the last words"),
        }
    }

    /// Looked at with each draw, so its words never stay behind.
    pub(crate) fn mic_words_in_field(&mut self, cx: &mut Context<Self>) {
        if self.settings.open {
            // Settings can cover the panel: never a microphone that's on
            // out of sight. Its last words still come.
            self.stop_dictation(cx);
        }
        let says = self.field_says(cx);
        if self.live_sound.said != says {
            self.live_sound.said = says;
            self.refresh_placeholder(cx);
        }
    }
}

/// What the microphone stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// Off: its icon alone.
    Off,
    /// Live listens, or what's said is written down.
    Red,
    /// The AI thinks or answers in Live: Send's colours (the owner,
    /// 2026-12-30).
    Filled,
    /// The same beside Send or Stop: a line only, so one of them is coloured.
    Line,
}

/// What it stands on now, with `n` buttons after it.
pub(crate) fn look(sign: Option<LiveSign>, recording: bool, n: usize) -> Look {
    match sign {
        _ if recording => Look::Red,
        None => Look::Off,
        Some(LiveSign::Listening) => Look::Red,
        Some(LiveSign::Thinking | LiveSign::Speaking) if n > 0 => Look::Line,
        Some(LiveSign::Thinking | LiveSign::Speaking) => Look::Filled,
    }
}

/// Its name, and its hint's words. `live`: a press turns Live on.
fn name(sign: Option<LiveSign>, recording: bool, live: bool) -> SharedString {
    match sign {
        Some(s) => format!("Turn off Live, {}", s.words().to_lowercase()).into(),
        None if recording => "Stop recording".into(),
        None if live => "Turn on Live".into(),
        None => "Record".into(),
    }
}

/// The microphone, with `n` buttons after it.
pub(crate) fn mic(ws: &Workspace, n: usize, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let now = cx.background_executor().now();
    ws.live_sound.beside(n, now);
    let sign = crate::ai_mark::live_sign(ws.live_on, ws.chat.read(cx));
    let recording = ws.dictation.is_some();
    let (provider, quiz) = {
        let c = ws.chat.read(cx);
        (c.provider, c.quiz.is_some())
    };
    let says = match sign {
        None if ws.writes_last_words() => "Record, writing the last words".into(),
        _ => name(sign, recording, can_do_live(provider) && !quiz),
    };
    let button = div()
        .id("agent-mic")
        .debug_selector(|| "agent-mic".into())
        .role(gpui::Role::Button)
        .aria_label(says.clone())
        .tip_keeping_name(says, None)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_control();
    let (button, ink) = match look(sign, recording, n) {
        Look::Off => (button.hover(|d| d.bg(color::on_ai_box())), color::muted_foreground()),
        Look::Red => (button.bg(color::destructive()), color::destructive_fg()),
        Look::Filled => crate::agent_panel::filled_or_line(button, false),
        Look::Line => crate::agent_panel::filled_or_line(button, true),
    };
    button
        .child(match sign {
            Some(s) => sound(ws, s, now, ink, cx),
            None if ws.writes_last_words() => sound(ws, LiveSign::Thinking, now, ink, cx),
            None => crate::design::icon("mic", 16., ink).into_any_element(),
        })
        .on_click(cx.listener(|ws, _, window, cx| ws.press_mic(window, cx)))
}

/// The bars or the dots.
fn sound(ws: &Workspace, sign: LiveSign, now: Instant, ink: Hsla, cx: &App) -> AnyElement {
    let since = ws.live_sound.since(sign, now);
    let clock = crate::ai_mark::elapsed(cx).filter(|_| !motion::ai_panel_still(cx));
    // The scene's clock at `at`.
    let ran = |at: Instant| clock.map(|ran| ran.saturating_sub(now.saturating_duration_since(at)));
    let moving = clock.is_some() && (sign != LiveSign::Listening || ws.live_sound.way.is_some());
    let row = |gap: f32| div().flex().items_center().justify_center().gap(px(gap)).size(px(18.));
    let bar = |i: usize| svg().path(BAR).debug_selector(move || format!("live-bar-{i}")).flex_none().w(px(WIDE)).h(px(TALL)).text_color(ink);
    let tall = |h: f32| Transformation::scale(size(1., h / TALL));
    let drawn = match sign {
        LiveSign::Thinking => row(3.)
            .children((0..3).map(|i| {
                let dot = svg().path(DOTTED).debug_selector(move || format!("live-dot-{i}")).flex_none().size(px(DOT)).text_color(ink);
                match clock.and(ran(since)) {
                    Some(at) => dot.with_timed_transformation(
                        TimedTransformation::new(crate::line_mark::round_from(at + later(i, DOT_LATER), ROUND))
                            .from(Transformation::alpha(DOT_FAINT))
                            .to(Transformation::alpha(1.))
                            .with_easing(Easing::EaseInOut)
                            .alternate()
                            .with_max_fps(FPS),
                    ),
                    None => dot,
                }
            })),
        LiveSign::Speaking => row(APART).children((0..5).map(|i| match clock.and(ran(since)) {
            Some(at) => bar(i).with_timed_transformation(
                TimedTransformation::new(crate::line_mark::round_from(at + later(i, WAVE_LATER), ROUND))
                    .from(tall(WAVE.0 - WAVE.1))
                    .to(tall(WAVE.0 + WAVE.1))
                    .with_easing(Easing::EaseInOut)
                    .alternate()
                    .with_max_fps(FPS),
            ),
            None => bar(i).with_transformation(tall(STILL[i])),
        })),
        LiveSign::Listening => {
            let still = ws.live_sound.heights(now);
            row(APART).children((0..5).map(|i| match (ws.live_sound.way, clock) {
                (Some((from, to, at)), Some(_)) if now.saturating_duration_since(at) < EASE => {
                    let round = crate::line_mark::round_from(ran(at).unwrap_or_default(), EASE.as_secs_f32());
                    bar(i).with_timed_transformation(TimedTransformation::new(round).from(tall(from[i])).to(tall(to[i])).with_easing(Easing::EaseOutQuint).with_max_fps(FPS))
                }
                (_, None) => bar(i).with_transformation(tall(STILL[i])),
                _ => bar(i).with_transformation(tall(still[i])),
            }))
        }
    };
    div()
        .debug_selector(move || format!("live-is-{}", sign.words()))
        .relative()
        .child(drawn)
        // For the tests: whether they move.
        .when(moving, |d| d.child(div().absolute().size_full().top_0().left_0().debug_selector(|| "live-moving".into())))
        .into_any_element()
}

/// Each is behind the one before it by `step` seconds: so much less of its
/// round has run (a whole round more, as it can't be below nothing).
fn later(i: usize, step: f32) -> Duration {
    Duration::from_secs_f32(ROUND - i as f32 * step)
}

const BAR: &str = "live-bar.svg";
const DOTTED: &str = "live-dot.svg";

/// The SVG called `path`, if it's one of these (`Assets`).
pub(crate) fn svg_of(path: &str) -> Option<&'static str> {
    match path {
        BAR => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 16"><rect width="2" height="16" rx="1" ry="1" fill="#000"/></svg>"##),
        DOTTED => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><circle cx="2" cy="2" r="2" fill="#000"/></svg>"##),
        _ => None,
    }
}

#[cfg(test)]
#[path = "live_button_tests.rs"]
mod tests;
