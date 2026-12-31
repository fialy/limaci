//! The welcome screen: the first thing a brand-new library shows, once
//! (`packs_ui::first_run`). The snail Limaci walks through its garden under
//! the words, for as long as it shows; leaving, the whole page fades, with
//! the example open behind it. The garden is the "Garden walk" that the owner
//! picked on 2026-12-31: `snail_garden` says what is where at one moment,
//! and `snail_garden_paint` paints it. Here is the page around it.
//!
//! **Frames**: 60 a second while the window can be seen, as the ground goes by
//! evenly (one takes about 3 ms of the processor, so not a 120 Hz screen's 120). None while it can't (its clock stands still then), none once it
//! has left, and none under Reduce Motion: the whole picture is there at
//! once, the snail stands, and leaving takes no time.
//! Nothing of it is stored but the mark that it was seen.

use crate::design::{Pointer, motion};
use crate::snail_garden::Garden;
use crate::snail_garden_paint;
use crate::ui::TitleBarExt;
use gpui::*;
use std::time::{Duration, Instant};

// ---- it comes ----

/// When the words begin to come, and how long they take.
const COME: (f64, f64) = (0.2, 0.7);

/// How much of the words is there. They rise by `RISES` meanwhile.
fn said(secs: f64) -> f64 {
    motion::ease_out(((secs - COME.0) / COME.1) as f32).into()
}
const RISES: f64 = 8.;

// ---- it leaves ----

/// How long the page takes to fade, in seconds.
const LEAVES: f64 = 0.45;

/// How much of the page is left `secs` after leaving.
fn left_over(secs: f64) -> f64 {
    let t = (secs / LEAVES).clamp(0., 1.);
    1. - t * t * (3. - 2. * t)
}

// ---- its colours ----

/// The words' and the button's own colours, whatever the theme (the
/// garden's are in `snail_garden`).
mod look {
    use super::{Hsla, rgb};
    use crate::theme::dark;

    fn of(light: u32, dark_v: u32) -> Hsla {
        rgb(if dark() { dark_v } else { light }).into()
    }
    /// The title and the sign-in line.
    pub fn title() -> Hsla {
        of(0x261628, 0xffffff)
    }
    pub fn sentence() -> Hsla {
        of(0x4e374e, 0xf5e4f8)
    }
    /// The button, and the edge of what has the keys.
    pub fn button() -> Hsla {
        of(crate::design::color::PLUM.0, 0xf1bcf7)
    }
    pub fn on_button() -> Hsla {
        of(0xffffff, 0x250c29)
    }
}

// ---- where the stage lies in the window ----

/// The garden fills the window; the words lie on a stage of this size.
const STAGE: (f64, f64) = (1000., 660.);

/// Points of the window for one of the stage's: as large as fits, up to a
/// little over its own size.
fn fit(w: f64, h: f64) -> f64 {
    (w / STAGE.0).min(h / STAGE.1).min(1.3)
}

/// The least between two frames of the walk: between one and two of a 120 Hz
/// screen's, and less than one at 60.
const EVERY: Duration = Duration::from_millis(12);

// ---- the view ----

pub(crate) enum WelcomeEvent {
    /// The example is opened: it's on its way out.
    Leaving,
    Gone,
    SignIn,
}

pub(crate) struct WelcomeScreen {
    focus: FocusHandle,
    /// Take the keys at the next render: it opens before the window's
    /// first render, which focuses the editor.
    focus_soon: bool,
    sign_in: bool,
    /// Tab went to "Sign in".
    on_sign_in: bool,
    /// Return, Space or Escape is down.
    pressed: bool,
    /// Its clock starts with its first render, and stands still while the
    /// window can't be seen: `away`, since then.
    since: Option<Instant>,
    away: Option<Instant>,
    seen: Option<Subscription>,
    leaving: Option<Instant>,
    /// Its last frame.
    drawn: Option<Instant>,
    garden: Garden,
}

impl EventEmitter<WelcomeEvent> for WelcomeScreen {}

/// What was drawn last, in the window's points.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    /// The garden's shapes, as one number.
    garden: u64,
    /// The baselines: the title's, the sentences', the sign-in line's.
    lines: [f64; 4],
    /// How much of the page is there.
    there: f64,
}

#[cfg(test)]
fn number(shapes: &[crate::snail_garden::Shape]) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(format!("{shapes:?}"))
}

#[cfg(test)]
thread_local! {
    /// The frames asked for so far.
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DRAWN: std::cell::Cell<Drawn> = const { std::cell::Cell::new(Drawn { garden: 0, lines: [0.; 4], there: 0. }) };
}

impl WelcomeScreen {
    pub fn new(sign_in: bool, cx: &mut Context<Self>) -> Self {
        // Another order of what the snail does each time.
        let garden = Garden::new(uuid::Uuid::new_v4().as_u64_pair().0);
        WelcomeScreen { focus: cx.focus_handle(), focus_soon: true, sign_in, on_sign_in: false, pressed: false, since: None, away: None, seen: None, leaving: None, drawn: None, garden }
    }

    /// Whether the keys are still its own, or nobody's: something else can
    /// take them while it fades.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || window.focused(cx).is_none()
    }

    /// Since it's leaving, in seconds.
    fn gone(&self, cx: &App) -> Option<f64> {
        self.leaving.map(|l| cx.background_executor().now().saturating_duration_since(l).as_secs_f64())
    }

    /// Its clock, in seconds. Out of sight it stands still, and goes on from
    /// there; once it's leaving, it stands.
    fn clock(&mut self, seen: bool, cx: &App) -> f64 {
        let now = cx.background_executor().now();
        let since = self.since.get_or_insert(now);
        if self.leaving.is_none() {
            match self.away {
                None if !seen => self.away = Some(now),
                Some(away) if seen => {
                    *since += now.saturating_duration_since(away);
                    self.away = None;
                }
                _ => {}
            }
        }
        self.away.or(self.leaving).unwrap_or(now).saturating_duration_since(*since).as_secs_f64()
    }

    /// Draws again at the screen's next frame that is `EVERY` after `drawn`:
    /// each one at 60 Hz, every other one at 120. If it was drawn for
    /// something else meanwhile, that one asks for the next.
    fn walk_on(&self, drawn: Instant, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, move |v, window, cx| {
            if v.drawn != Some(drawn) {
                return;
            }
            if cx.background_executor().now().saturating_duration_since(drawn) < EVERY {
                v.walk_on(drawn, window, cx);
            } else {
                cx.notify();
            }
        });
    }

    /// "Open the example", at any moment: the page fades as it is then.
    fn leave(&mut self, cx: &mut Context<Self>) {
        if self.leaving.is_some() {
            return;
        }
        self.leaving = Some(cx.background_executor().now());
        cx.emit(WelcomeEvent::Leaving);
        if motion::ai_panel_still(cx) {
            cx.emit(WelcomeEvent::Gone);
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(LEAVES)).await;
            let _ = this.update(cx, |_, cx| cx.emit(WelcomeEvent::Gone));
        })
        .detach();
        cx.notify();
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        if self.sign_in && self.leaving.is_none() {
            cx.emit(WelcomeEvent::SignIn);
        }
    }

    /// Return, Space and Escape act when they're let go: held longer, they
    /// would go on typing into the note that has the keys next.
    fn key_up(&mut self, ev: &KeyUpEvent, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.pressed) {
            return;
        }
        match ev.keystroke.key.as_str() {
            "enter" | "space" if self.on_sign_in => self.sign_in(cx),
            "enter" | "space" | "escape" => self.leave(cx),
            _ => {}
        }
    }

    fn key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "enter" | "space" | "escape" => self.pressed |= !ev.is_held,
            "tab" if self.sign_in => {
                self.on_sign_in = !self.on_sign_in;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

const TITLE: &str = "Welcome to Limaci";
const SENTENCES: [&str; 2] = ["Every skill starts as a few small chunks.", "Open one, try it, and see what you know."];
const SIGN_IN: [&str; 2] = ["Already have an account?", "Sign in"];

fn shaped(s: impl Into<SharedString>, size: f64, weight: FontWeight, color: Hsla, window: &Window) -> ShapedLine {
    let s = s.into();
    let mut font = window.text_style().font();
    font.weight = weight;
    let run = TextRun { len: s.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(s, px(size as f32), &[run], None)
}

/// A line of words, in parts: each with its left edge from the line's.
struct Line {
    parts: Vec<(ShapedLine, Pixels)>,
    width: Pixels,
    /// Its baseline, from the page's top.
    y: f64,
}

impl Line {
    fn new(s: &'static str, size: f64, weight: FontWeight, color: Hsla, y: f64, window: &Window) -> Self {
        let line = shaped(s, size, weight, color, window);
        Line { width: line.width(), parts: vec![(line, px(0.))], y }
    }

    /// With each letter `by` nearer to the one before it. (GPUI has no
    /// letter spacing. The font's own spacing between two letters stays.)
    fn closer(s: &'static str, size: f64, weight: FontWeight, color: Hsla, by: f64, y: f64, window: &Window) -> Self {
        let line = shaped(s, size, weight, color, window);
        let near = |n: usize| px((by * n as f64) as f32);
        let parts: Vec<_> = s.char_indices().enumerate().map(|(n, (i, c))| (shaped(c.to_string(), size, weight, color, window), line.x_for_index(i) - near(n))).collect();
        Line { width: line.width() - near(parts.len() - 1), parts, y }
    }

    fn paint(&self, page: Point<Pixels>, window: &mut Window, cx: &mut App) {
        for (part, x) in &self.parts {
            let at = page + point(*x, px(self.y as f32) - part.ascent);
            let _ = part.paint(at, part.ascent + part.descent, TextAlign::Left, None, window, cx);
        }
    }
}

impl Render for WelcomeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_soon) {
            window.focus(&self.focus, cx);
        }
        if self.seen.is_none() {
            self.seen = Some(cx.observe_window_visibility(window, |v, now, _, cx| {
                // Here, not in the next render: out of sight there's none.
                v.clock(now.is_visible(), cx);
                if now.is_visible() {
                    cx.notify();
                }
            }));
        }
        let seen = window.is_visible();
        let gone = self.gone(cx);
        // None: it stands still, whole. While it leaves, nothing moves
        // either: it's as it was at that moment.
        let secs = (!motion::ai_panel_still(cx)).then(|| self.clock(seen, cx));
        if secs.is_some() && seen && gone.is_none_or(|g| g < LEAVES) {
            #[cfg(test)]
            ASKED.set(ASKED.get() + 1);
            let now = cx.background_executor().now();
            self.drawn = Some(now);
            self.walk_on(now, window, cx);
        }

        let view = window.viewport_size();
        let (w, h) = (f64::from(f32::from(view.width)), f64::from(f32::from(view.height)));
        let k = fit(w, h);
        let top = |y: f64| (h - STAGE.1 * k) / 2. + y * k;
        // The small lines stay readable in a small window, and the buttons
        // shrink less than the rest.
        let small = (18. * k).max(12.);
        let b = k.clamp(0.8, 1.15);
        let big = |s: f64| px((s * b) as f32);

        let much = secs.map_or(1., said);
        let rise = RISES * k * (1. - much);
        let sentence = |i: usize| Line::new(SENTENCES[i], small, FontWeight::NORMAL, look::sentence(), top(154.) + i as f64 * (27. * k).max(18.) + rise, window);
        let lines = [Line::closer(TITLE, 46. * k, FontWeight::BOLD, look::title(), 1.3 * k, top(112.) + rise, window), sentence(0), sentence(1)];
        let link = shaped(SIGN_IN.join(" "), 16. * b, FontWeight::NORMAL, look::title(), window);

        let wide = lines.iter().map(|l| l.width).fold(px(0.), Pixels::max);
        let button = top(209.);
        let sign_in_line = button + 81. * b;
        let there = gone.map_or(1., left_over);

        // The snail hides from the pointer, unless the page is on its way out.
        let pointer = (gone.is_none() && window.is_window_hovered()).then(|| window.mouse_position()).map(|p| (f64::from(f32::from(p.x)) / k, f64::from(f32::from(p.y)) / k));
        let shapes = self.garden.draw(w / k, h / k, secs.unwrap_or(0.), pointer, crate::theme::dark(), secs.is_none());
        #[cfg(test)]
        DRAWN.set(Drawn {
            garden: number(&shapes),
            lines: [lines[0].y, lines[1].y, lines[2].y, sign_in_line],
            there,
        });
        let garden = canvas(|_, _, _| (), move |page, _, window, _| snail_garden_paint::paint(&shapes, k, page.origin, window));
        let words = div()
            .debug_selector(|| "welcome-words".into())
            .absolute()
            .left(px((w as f32 - f32::from(wide)) / 2.))
            .top_0()
            .w(wide)
            .h(px((lines[2].y + small / 2.) as f32))
            .opacity(much as f32)
            .child(canvas(|_, _, _| (), move |b, _, window, cx| lines.iter().for_each(|l| l.paint(b.origin + point((wide - l.width) / 2., px(0.)), window, cx))).size_full());

        let has_keys = self.focus.is_focused(window);
        let open = div()
            .id("welcome-open")
            .debug_selector(|| "welcome-open".into())
            .role(Role::Button)
            .aria_label("Open the example")
            .absolute()
            .left((px(w as f32) - big(187.)) / 2.)
            .top(px(button as f32))
            .w(big(187.))
            .h(big(48.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(big(14.))
            .bg(look::button())
            .text_color(look::on_button())
            .text_size(big(17.))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .no_drag()
            .cursor_control()
            .hover(|d| d.bg(look::button().opacity(0.8)))
            .on_click(cx.listener(|v, _, _, cx| v.leave(cx)))
            .child("Open the example");
        let sign_in = self.sign_in.then(|| {
            // In the middle under the button, its words on their baseline.
            let baseline = px(sign_in_line as f32);
            let line = div()
                .id("welcome-sign-in")
                .debug_selector(|| "welcome-sign-in".into())
                .role(Role::Button)
                .aria_label(SIGN_IN.join(" "))
                .h(big(32.))
                .px(big(6.))
                .flex()
                .items_center()
                .gap(big(4.))
                .rounded(big(8.))
                .border_2()
                .border_color(if has_keys && self.on_sign_in { look::button() } else { transparent_black() })
                .text_size(big(16.))
                .whitespace_nowrap()
                .no_drag()
                .cursor_control()
                .on_click(cx.listener(|v, _, _, cx| v.sign_in(cx)))
                .child(SIGN_IN[0])
                .child(div().underline().child(SIGN_IN[1]));
            div().absolute().left_0().right_0().top(baseline - (link.ascent - link.descent) / 2. - big(16.)).flex().justify_center().child(line)
        });

        div()
            .id("welcome-screen")
            .debug_selector(|| "welcome-screen".into())
            .role(Role::Group)
            // One telling for VoiceOver.
            .aria_label(format!("{TITLE}. {}", SENTENCES.join(" ")))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, ev, _, cx| v.key(ev, cx)))
            .on_key_up(cx.listener(|v, ev, _, cx| v.key_up(ev, cx)))
            .absolute()
            .inset_0()
            .overflow_hidden()
            // The app takes no clicks until it's gone.
            .occlude()
            .text_color(look::title())
            .opacity(there as f32)
            .child(garden.absolute().inset_0())
            // The window moves by its top, as ever.
            .child(div().id("welcome-top").absolute().top_0().left_0().right_0().h(px(38.)).title_bar())
            .child(words)
            .child(open)
            .children(sign_in)
    }
}

#[cfg(test)]
#[path = "welcome_screen_tests.rs"]
mod tests;
