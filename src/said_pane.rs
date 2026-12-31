//! Get Feedback on a recording: the pane beside its note. First its words
//! (`said`), to check against the sound, as nothing Whisper writes is sure
//! to be what was said; then, once they're sent, Claude's feedback.
//!
//! The words, what was changed in them and the feedback are in memory
//! only, for as long as the app runs, and never in the note. They're the
//! app's (`Shared::said`), one for each recording; a window shows one at a
//! time, while the recording's note is open in it.

use crate::app::{Provider, Workspace};
use crate::chat::ChildHandle;
use crate::clip::Sound;
use crate::design::button::{Kind, button, icon_inline};
use crate::design::text_field::{TextField, TextFieldEvent};
use crate::design::tooltip::Tipped;
use crate::design::{Pointer, alpha, color, scroll, shape};
use crate::said::{self, Answer, Feedback, Point, Quote, Word};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use learning_skills_core::{BlockId, BlockKind, DocId};
use learning_skills_speech::{HeardWord, SpeechError};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

/// Get Feedback, parked by the owner on 30 December 2026: off, it hides the
/// item in a recording's menu, the only way to this pane, and nothing else
/// opens the pane. Its code and tests stay (docs/BACKLOG.md).
pub const GET_FEEDBACK: bool = false;

#[cfg(not(test))]
pub fn get_feedback_on() -> bool {
    GET_FEEDBACK
}
#[cfg(test)]
pub use tests::get_feedback_on;

pub const TITLE: &str = "Is this exactly what you said?";
pub const MARKED: &str = "Marked words are ones Whisper was unsure of.";
pub const UNMARKED: &str = "A word without a mark can still be wrong, so listen along too.";
pub const PRESS: &str = "Press a word to hear it and change it.";
pub const REALLY: &str = "What did you really say? Keep your own mistakes.";
const NO_WORDS: &str = "Whisper heard no words in this recording.";
const NO_SOUND: &str = "This recording couldn\u{2019}t be played.";
const LOCKED: &str = "This note is locked from AI, so nothing was sent.";
const NOTE_GONE: &str = "This recording\u{2019}s note is gone, so nothing was sent.";
const AS_IT_CAME: &str = "The AI helper answered in another form than asked. This is its answer as it came; its quotes weren\u{2019}t compared with your transcript.";
const NOT_YOURS: &str = "The AI helper\u{2019}s wording, not in your transcript:";

/// The pane's width, and its least in a narrow window.
const W: f32 = 400.;
const LEAST_W: f32 = 300.;
/// "Slower".
const SLOW: f32 = 0.7;
/// A word is played with a little of what's around it.
const AROUND: f32 = 0.12;
/// How often what's spoken is looked at.
const TICK: Duration = Duration::from_millis(40);

/// What the pane asks of its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SaidEvent {
    Close,
    /// Its sound started: what else plays stops.
    Sounds,
    Send,
    /// The word's field closed: the keys go back to the note.
    KeysBack,
}

/// News of the transcript.
enum Heard {
    /// 0 to 1.
    Part(f32),
    Done(Result<Option<Vec<HeardWord>>, SpeechError>),
}

enum Words {
    /// Being heard, this much done.
    Hearing(f32),
    /// Not heard: why, in plain words, and what to do.
    Not(String),
    There,
}

struct Edit {
    word: usize,
    field: Entity<TextField>,
    _typed: Subscription,
}

struct Playing {
    sound: Box<dyn Sound>,
    /// It stops there; else at the recording's end.
    until: Option<f32>,
    /// It's Listen Along: a pause remembers its place.
    along: bool,
    _clock: Task<()>,
}

enum Ask {
    No,
    Waiting,
    Failed(String),
}

pub struct Said {
    pub(crate) note: DocId,
    /// The recording's `src`: a new take is another one.
    src: String,
    name: String,
    file: PathBuf,
    /// The language it's heard in: chosen anew in Settings, it's another one.
    locale: String,
    /// The window whose pane it's in: one at a time.
    seat: Option<EntityId>,
    state: Words,
    pub(crate) words: Vec<Word>,
    /// Set: the hearing stops.
    stop: Arc<AtomicBool>,
    hearing: Option<Task<()>>,
    edit: Option<Edit>,
    playing: Option<Playing>,
    /// Where Listen Along goes on.
    along_at: f32,
    slower: bool,
    /// The word that's spoken now.
    spoken: Option<usize>,
    /// Something to say under the words.
    notice: Option<String>,
    ask: Ask,
    asking: Option<Task<()>>,
    child: ChildHandle,
    /// All that Claude was sent, and what it said of it.
    sent: String,
    answer: Option<Answer>,
    show_answer: bool,
    show_sent: bool,
    words_scroll: ScrollHandle,
    answer_scroll: ScrollHandle,
    /// Tests: what would have been sent, and where the answer goes.
    #[cfg(test)]
    pub(crate) asked: Vec<(String, async_channel::Sender<Result<String, String>>)>,
}

impl EventEmitter<SaidEvent> for Said {}

#[cfg(not(test))]
fn sound(path: &std::path::Path, at: f32, rate: f32) -> Result<Box<dyn Sound>, String> {
    learning_skills_speech::Player::play_at(path, at, rate).map(|p| Box::new(p) as Box<dyn Sound>).map_err(|e| format!("{e:?}"))
}

#[cfg(not(test))]
fn transcribe(file: &std::path::Path, locale: &str, stop: &AtomicBool, part: &mut dyn FnMut(f32)) -> Result<Option<Vec<HeardWord>>, SpeechError> {
    learning_skills_speech::transcribe(file, locale, &crate::settings::whisper_folder(), stop, part)
}

#[cfg(test)]
use tests::{sound, transcribe};

/// Why there's no transcript, and what to do.
fn why_not(e: SpeechError) -> String {
    match e {
        SpeechError::NoModel if matches!(crate::settings::whisper_state(), learning_skills_speech::WhisperState::Broken(_)) => {
            "One of Whisper\u{2019}s files can\u{2019}t be used. Settings \u{203A} AI \u{203A} More AI settings says which one. Put the right one in its place, then press Try Again.".into()
        }
        SpeechError::NoModel => format!(
            "Whisper\u{2019}s files aren\u{2019}t on this Mac. Put ggml-large-v3-turbo.bin and ggml-silero-v6.2.0.bin in this folder, then press Try Again:\n{}",
            crate::settings::whisper_folder().display()
        ),
        SpeechError::UnsupportedLanguage(l) => format!("Whisper doesn\u{2019}t know the language {l}. Choose another speech language in Settings \u{203A} AI \u{203A} More AI settings, then press Try Again."),
        SpeechError::Backend(why) => format!("This recording couldn\u{2019}t be written out: {why}"),
        _ => "This recording couldn\u{2019}t be written out.".into(),
    }
}

impl Said {
    fn new(note: DocId, src: String, name: String, file: PathBuf, locale: String, cx: &mut Context<Self>) -> Self {
        cx.on_app_quit(|s, _| {
            s.stop.store(true, SeqCst);
            ChildHandle::kill_all_before_quit(std::slice::from_ref(&s.child), crate::chat::quit_wait());
            async {}
        })
        .detach();
        let mut s = Self {
            note,
            src,
            name,
            file,
            locale,
            seat: None,
            state: Words::Hearing(0.),
            words: Vec::new(),
            stop: Default::default(),
            hearing: None,
            edit: None,
            playing: None,
            along_at: 0.,
            slower: false,
            spoken: None,
            notice: None,
            ask: Ask::No,
            asking: None,
            child: ChildHandle::default(),
            sent: String::new(),
            answer: None,
            show_answer: false,
            show_sent: false,
            words_scroll: ScrollHandle::new(),
            answer_scroll: ScrollHandle::new(),
            #[cfg(test)]
            asked: Vec::new(),
        };
        s.hear(cx);
        s
    }

    // ---- the transcript ----

    /// Write the recording out, on a thread of its own.
    fn hear(&mut self, cx: &mut Context<Self>) {
        self.state = Words::Hearing(0.);
        self.stop = Default::default();
        let (stop, file, locale) = (self.stop.clone(), self.file.clone(), self.locale.clone());
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            let part = tx.clone();
            let done = transcribe(&file, &locale, &stop, &mut |p| _ = part.try_send(Heard::Part(p)));
            let _ = tx.try_send(Heard::Done(done));
        });
        self.hearing = Some(cx.spawn(async move |this, cx| {
            while let Ok(h) = rx.recv().await {
                if this.update(cx, |s, cx| s.heard(h, cx)).is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn heard(&mut self, h: Heard, cx: &mut Context<Self>) {
        self.state = match h {
            Heard::Part(p) => Words::Hearing(p),
            Heard::Done(Ok(Some(w))) if w.is_empty() => Words::Not(NO_WORDS.into()),
            Heard::Done(Ok(Some(w))) => {
                self.words = w.into_iter().map(Word::new).collect();
                Words::There
            }
            Heard::Done(Ok(None)) => Words::Not("Stopped.".into()),
            Heard::Done(Err(e)) => Words::Not(why_not(e)),
        };
        cx.notify();
    }

    fn stop_hearing(&mut self, cx: &mut Context<Self>) {
        self.stop.store(true, SeqCst);
        self.hearing = None;
        self.state = Words::Not("Stopped.".into());
        cx.notify();
    }

    // ---- the sound ----

    fn play(&mut self, from: f32, until: Option<f32>, along: bool, cx: &mut Context<Self>) {
        self.playing = None;
        let rate = if self.slower { SLOW } else { 1. };
        match sound(&self.file, from, rate) {
            Ok(sound) => {
                let clock = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(TICK).await;
                        if !this.update(cx, |s, cx| s.tick(cx)).unwrap_or(false) {
                            return;
                        }
                    }
                });
                self.playing = Some(Playing { sound, until, along, _clock: clock });
                self.notice = None;
                cx.emit(SaidEvent::Sounds);
            }
            Err(e) => {
                eprintln!("learning-skills-app: a recording didn't play: {e}");
                self.notice = Some(NO_SOUND.into());
            }
        }
        self.look(cx);
        cx.notify();
    }

    /// Which word is spoken now; it's kept in sight.
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = self.playing.as_ref().and_then(|p| said::spoken_at(&self.words, p.sound.time()));
        if now != self.spoken {
            self.spoken = now;
            if let Some(i) = now.filter(|_| self.playing.as_ref().is_some_and(|p| p.along)) {
                self.words_scroll.scroll_to_item(i);
            }
            cx.notify();
        }
    }

    /// Whether the clock goes on.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(p) = &self.playing else { return false };
        let ended = !p.sound.playing();
        if ended || p.until.is_some_and(|u| p.sound.time() >= u) {
            if p.along {
                self.along_at = 0.;
            }
            self.playing = None;
            self.look(cx);
            cx.notify();
            return false;
        }
        self.look(cx);
        true
    }

    /// What sounds here stops; Listen Along remembers where it was.
    pub(crate) fn hush(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.playing.take() else { return };
        if p.along {
            self.along_at = p.sound.time();
        }
        self.look(cx);
        cx.notify();
    }

    fn listening(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| p.along)
    }

    fn listen_along(&mut self, cx: &mut Context<Self>) {
        if self.listening() {
            self.hush(cx);
        } else {
            self.play(self.along_at, None, true, cx);
        }
    }

    fn set_slower(&mut self, cx: &mut Context<Self>) {
        self.slower = !self.slower;
        if let Some(p) = &self.playing {
            let (at, until, along) = (p.sound.time(), p.until, p.along);
            self.play(at, until, along, cx);
        }
        cx.notify();
    }

    fn play_part(&mut self, from: f32, to: f32, cx: &mut Context<Self>) {
        // Listen Along goes on later from where it was.
        self.hush(cx);
        self.play((from - AROUND).max(0.), Some(to + AROUND), false, cx);
    }

    /// The pane of window `me` is gone, if it's the one it was in.
    fn leave(&mut self, me: EntityId, cx: &mut Context<Self>) {
        if self.seat == Some(me) {
            self.hush(cx);
            self.keep_typed(cx);
            (self.seat, self.edit) = (None, None);
        }
    }

    // ---- a word ----

    /// The pane goes on to something else: what's typed is kept.
    fn keep_typed(&mut self, cx: &App) {
        let Some(e) = &self.edit else { return };
        let typed = e.field.read(cx).text().trim().to_string();
        if let Some(w) = self.words.get_mut(e.word).filter(|w| w.text() != typed) {
            w.save(&typed);
        }
    }

    fn keep_word(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.keep_typed(cx);
        self.close_word(window, cx);
    }

    fn press(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        // Not `keep_word`: the keys go to the next field, not to the note.
        self.keep_typed(cx);
        let Some(w) = self.words.get(i) else { return };
        let (text, from, to) = (w.text().to_string(), w.heard.start, w.heard.end);
        // A new field each time: its undo never brings another word back.
        // It checks no spelling, and nothing corrects what's typed in it.
        let field = cx.new(|cx| {
            let mut f = TextField::new(cx).placeholder("Nothing was said here").edit_menu();
            f.set_text(&text, cx);
            f.select_all(cx);
            f
        });
        let typed = cx.subscribe_in(&field, window, |s, _, ev: &TextFieldEvent, window, cx| match ev {
            TextFieldEvent::Changed => cx.notify(),
            TextFieldEvent::Submit { .. } => s.save_word(window, cx),
            TextFieldEvent::Cancel => s.close_word(window, cx),
        });
        window.focus(&field.focus_handle(cx), cx);
        self.edit = Some(Edit { word: i, field, _typed: typed });
        self.play_part(from, to, cx);
    }

    fn save_word(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(e) = &self.edit else { return };
        let typed = e.field.read(cx).text().to_string();
        if let Some(w) = self.words.get_mut(e.word) {
            w.save(&typed);
        }
        self.close_word(window, cx);
    }

    fn close_word(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(e) = self.edit.take() {
            // Only if they're still here, not in the note or a message.
            if e.field.focus_handle(cx).is_focused(window) {
                cx.emit(SaidEvent::KeysBack);
            }
            cx.notify();
        }
    }

    fn hear_word_again(&mut self, cx: &mut Context<Self>) {
        if let Some(w) = self.edit.as_ref().and_then(|e| self.words.get(e.word)) {
            self.play_part(w.heard.start, w.heard.end, cx);
        }
    }

    fn word_back(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(w) = self.edit.as_ref().and_then(|e| self.words.get_mut(e.word)) {
            w.back();
        }
        self.close_word(window, cx);
    }

    // ---- Claude ----

    pub(crate) fn waiting(&self) -> bool {
        matches!(self.ask, Ask::Waiting)
    }

    fn refuse(&mut self, why: String, cx: &mut Context<Self>) {
        self.ask = Ask::Failed(why);
        cx.notify();
    }

    fn send(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.hush(cx);
        self.child = ChildHandle::default();
        self.sent = format!("{}\n\n{prompt}", said::RULES);
        self.ask = Ask::Waiting;
        let (tx, rx) = async_channel::bounded(1);
        #[cfg(test)]
        self.asked.push((prompt, tx));
        // Never a real call in tests.
        #[cfg(not(test))]
        {
            let child = self.child.clone();
            std::thread::spawn(move || tx.send_blocking(crate::page_claude::ask_words(said::RULES, &prompt, &child)));
        }
        // As they were sent: words changed meanwhile aren't what it read.
        let words = self.words.clone();
        self.asking = Some(cx.spawn(async move |this, cx| {
            let got = rx.recv().await.unwrap_or_else(|_| Err("The AI helper gave no answer.".into()));
            let _ = this.update(cx, |s, cx| {
                match got {
                    Ok(a) => {
                        s.answer = Some(said::answer(&a, &words));
                        // Not over a word that's being changed: there's
                        // Show Feedback for it.
                        (s.ask, s.show_answer, s.show_sent) = (Ask::No, s.edit.is_none(), false);
                        s.answer_scroll = ScrollHandle::new();
                    }
                    Err(why) => s.ask = Ask::Failed(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Stop waiting for Claude: whether it was.
    pub(crate) fn stop_asking(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.waiting() {
            return false;
        }
        self.child.kill();
        (self.asking, self.ask) = (None, Ask::No);
        cx.notify();
        true
    }
}

// ---- drawing ----

fn small(s: impl Into<SharedString>) -> Div {
    div().text_size(px(shape::ui_small())).line_height(px(17.)).text_color(color::muted_foreground()).child(s.into())
}

fn body(s: impl Into<SharedString>) -> Div {
    div().text_size(px(shape::ui_text())).line_height(px(20.)).text_color(color::foreground()).child(s.into())
}

fn heading(s: &'static str) -> Div {
    body(s).font_weight(FontWeight::SEMIBOLD).pt(px(6.))
}

impl Said {
    fn word(&self, i: usize, w: &Word, cx: &mut Context<Self>) -> AnyElement {
        let picked = self.edit.as_ref().is_some_and(|e| e.word == i);
        let (marked, spoken) = (w.marked(), self.spoken == Some(i));
        let text = if w.removed() { w.heard.text.clone() } else { w.text().to_string() };
        div()
            .id(("said-word", i))
            .debug_selector(move || format!("said-word-{i}"))
            .flex_none()
            .max_w_full()
            .px(px(if w.heard.glued { 0. } else { 2. }))
            .rounded(px(shape::radius_small()))
            .border_b_2()
            .border_color(if marked { color::warning() } else { transparent_black() })
            .text_size(px(15.))
            .line_height(px(23.))
            .cursor_control()
            .when(marked, |d| d.bg(color::warning_soft()).child(div().debug_selector(move || format!("said-marked-{i}"))))
            .when(w.changed(), |d| d.text_color(color::link()))
            .when(w.removed(), |d| d.line_through().text_color(color::muted_foreground()))
            .when(!spoken && !picked, |d| d.hover(|d| d.bg(color::hover_on_page())))
            .when(picked, |d| d.bg(color::selection()))
            .when(spoken, |d| d.bg(color::button_primary()).text_color(color::button_primary_foreground()).child(div().debug_selector(move || format!("said-spoken-{i}"))))
            .child(text)
            .on_click(cx.listener(move |s, _, window, cx| s.press(i, window, cx)))
            .into_any_element()
    }

    /// The word pressed: what was really said there.
    fn word_card(&self, e: &Edit, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.words.get(e.word)?;
        let same = e.field.read(cx).text().trim() == w.text();
        let save = if same && w.marked() { "It\u{2019}s Right" } else { "Save Word" };
        Some(
            div()
                .debug_selector(|| "said-card".into())
                .flex_none()
                .mx(px(16.))
                .mb(px(4.))
                .p(px(12.))
                .rounded(px(shape::radius()))
                .bg(color::card())
                .border_1()
                .border_color(color::border())
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(body(REALLY))
                .child(
                    div()
                        .debug_selector(|| "said-field".into())
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(shape::radius()))
                        .bg(color::field())
                        .border_1()
                        .border_color(color::field_edge(color::border()))
                        .flex()
                        .child(e.field.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(button("said-save", save, Kind::Primary, true).on_click(cx.listener(|s, _, window, cx| s.save_word(window, cx))))
                        .child(button("said-again", "Hear Again", Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| s.hear_word_again(cx))))
                        .when(w.changed(), |d| {
                            let back = format!("Back to \u{201c}{}\u{201d}", w.heard.text);
                            d.child(button("said-back", back, Kind::Secondary, true).on_click(cx.listener(|s, _, window, cx| s.word_back(window, cx))))
                        }),
                )
                .into_any_element(),
        )
    }

    fn transcript(&self, cx: &mut Context<Self>) -> AnyElement {
        let col = || div().flex_1().min_h_0().flex().flex_col();
        match &self.state {
            Words::Hearing(part) => {
                let part = part.clamp(0., 1.);
                let bar = div().h(px(4.)).w_full().rounded_full().bg(color::muted()).child(div().h_full().w(relative(part.max(0.02))).rounded_full().bg(color::button_primary()));
                col()
                    .px(px(16.))
                    .gap(px(12.))
                    .child(body(format!("Whisper is writing out what you said, in {}, on this Mac. {}%", crate::settings::language_name(&self.locale), (part * 100.).round())).debug_selector(|| "said-hearing".into()))
                    .child(bar)
                    .child(div().flex().child(button("said-cancel", "Cancel", Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| s.stop_hearing(cx)))))
                    .into_any_element()
            }
            Words::Not(why) => col()
                .px(px(16.))
                .gap(px(12.))
                .child(body(why.clone()).debug_selector(|| "said-not".into()))
                .child(div().flex().child(button("said-retry", "Try Again", Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| {
                    // Another may have been chosen for this.
                    s.locale = crate::settings::whisper_locale();
                    s.hear(cx);
                }))))
                .into_any_element(),
            Words::There => {
                let words: Vec<_> = self.words.iter().enumerate().map(|(i, w)| self.word(i, w, cx)).collect();
                let gap = if self.words.iter().any(|w| w.heard.glued) { 0. } else { 1. };
                let listen = if self.listening() { "Pause" } else { "Listen Along" };
                let slower = button("said-slower", "Slower", Kind::Secondary, true).when(self.slower, |d| d.bg(color::selection()));
                col()
                    .child(
                        div()
                            .flex_none()
                            .px(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(small(format!("{PRESS} {MARKED} {UNMARKED}")))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(button("said-listen", listen, Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| s.listen_along(cx))))
                                    .child(slower.on_click(cx.listener(|s, _, _, cx| s.set_slower(cx)))),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                scroll::vertical(div().id("said-words"))
                                    .track_scroll(&self.words_scroll)
                                    .size_full()
                                    .px(px(14.))
                                    .py(px(12.))
                                    .flex()
                                    .flex_wrap()
                                    .content_start()
                                    .gap_x(px(gap))
                                    .gap_y(px(3.))
                                    .children(words),
                            )
                            .child(scroll::bar("said-words-bar", self.words_scroll.clone())),
                    )
                    .children(self.edit.as_ref().and_then(|e| self.word_card(e, cx)))
                    .child(self.foot(cx))
                    .into_any_element()
            }
        }
    }

    /// Send to the AI helper, and how many marked words are left.
    fn foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let row = div().flex().flex_wrap().items_center().gap(px(10.));
        let row = if self.waiting() {
            row.child(body("The AI helper is reading what you said\u{2026}").debug_selector(|| "said-waiting".into()))
                .child(button("said-stop", "Cancel", Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| _ = s.stop_asking(cx))))
        } else {
            let left = match said::marked_left(&self.words) {
                0 => "No marked words left".to_string(),
                1 => "1 marked word left".into(),
                n => format!("{n} marked words left"),
            };
            row.child(button("said-send", "Send to the AI helper", Kind::Primary, true).on_click(cx.listener(|s, _, window, cx| {
                s.keep_word(window, cx);
                cx.emit(SaidEvent::Send);
            })))
                .child(small(left).debug_selector(|| "said-left".into()))
                .when(self.answer.is_some(), |d| {
                    d.child(button("said-feedback", "Show Feedback", Kind::Secondary, true).on_click(cx.listener(|s, _, window, cx| {
                        s.keep_word(window, cx);
                        s.show_answer = true;
                        s.hush(cx);
                        cx.notify();
                    })))
                })
        };
        let trouble = self.notice.clone().or_else(|| match &self.ask {
            Ask::Failed(why) => Some(why.clone()),
            _ => None,
        });
        div()
            .flex_none()
            .px(px(16.))
            .pt(px(10.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(trouble.map(|t| body(t).text_color(color::destructive_fg()).debug_selector(|| "said-trouble".into())))
            .child(row)
            .child(small("The AI helper gets these words and the note, never the sound."))
            .into_any_element()
    }

    /// Words of yours, with the button that plays them; or Claude's, said
    /// to be so.
    fn quote(&self, id: String, q: &Quote, cx: &mut Context<Self>) -> AnyElement {
        let Some((from, to)) = q.at else {
            return div().flex().flex_col().debug_selector(move || format!("{id}-not")).child(small(NOT_YOURS)).child(body(q.words.clone()).text_color(color::muted_foreground())).into_any_element();
        };
        let sel = id.clone();
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .child(body(format!("\u{201c}{}\u{201d}", q.words)).min_w_0().flex_shrink(1.))
            .child(
                div()
                    .id(SharedString::from(id))
                    .debug_selector(move || sel.clone())
                    .flex_none()
                    .h(px(20.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(shape::radius_small()))
                    .bg(color::muted())
                    .hover(|d| d.bg(color::secondary_hover()))
                    .cursor_control()
                    .text_size(px(shape::ui_small()))
                    .text_color(color::foreground())
                    .child(crate::design::icon("play", 10., color::muted_foreground()))
                    .child(crate::clip::clock(from))
                    .tip("Hear this moment", None)
                    .on_click(cx.listener(move |s, _, _, cx| s.play_part(from, to, cx))),
            )
            .into_any_element()
    }

    fn points(&self, title: &'static str, key: &str, points: &[Point], cx: &mut Context<Self>) -> Div {
        let rows: Vec<_> = points
            .iter()
            .enumerate()
            .map(|(i, p)| div().flex().flex_col().gap(px(3.)).child(body(p.text.clone())).children(p.quote.as_ref().map(|q| self.quote(format!("said-{key}-{i}"), q, cx))))
            .collect();
        let none = rows.is_empty();
        div().flex().flex_col().gap(px(8.)).child(heading(title)).children(rows).when(none, |d| d.child(small("The AI helper named nothing here.")))
    }

    fn feedback(&self, f: &Feedback, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let labelled = |label: &'static str, what: AnyElement| div().flex().gap(px(8.)).child(small(label).flex_none().w(px(56.)).pt(px(1.))).child(div().flex_1().min_w_0().child(what));
        let mistakes: Vec<_> = f
            .mistakes
            .iter()
            .enumerate()
            .map(|(i, m)| {
                div()
                    .p(px(10.))
                    .rounded(px(shape::radius()))
                    .bg(color::card())
                    .border_1()
                    .border_color(color::border())
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(labelled("You said", self.quote(format!("said-mistake-{i}"), &m.said, cx)))
                    .child(labelled("Say", body(m.say.clone()).into_any_element()))
                    .child(labelled("Why", body(m.why.clone()).into_any_element()))
            })
            .collect();
        let none = mistakes.is_empty();
        vec![
            self.points("What you got right", "right", &f.right, cx).into_any_element(),
            self.points("What was wrong", "wrong", &f.wrong, cx).into_any_element(),
            self.points("What you left out", "left", &f.left_out, cx).into_any_element(),
            div()
                .mt(px(6.))
                .pt(px(8.))
                .border_t_1()
                .border_color(color::panel_hairline())
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(heading("Language mistakes"))
                .children(mistakes)
                .when(none, |d| d.child(small("The AI helper named nothing here.")))
                .into_any_element(),
        ]
    }

    fn answered(&self, a: &Answer, cx: &mut Context<Self>) -> AnyElement {
        let parts = match a {
            Answer::Read(f) => self.feedback(f, cx),
            Answer::AsIs(s) => vec![small(AS_IT_CAME).into_any_element(), body(s.clone()).debug_selector(|| "said-as-is".into()).into_any_element()],
        };
        let sent = if self.show_sent { "Hide what the AI helper received" } else { "What the AI helper received" };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        scroll::vertical(div().id("said-answer"))
                            .track_scroll(&self.answer_scroll)
                            .size_full()
                            .px(px(16.))
                            .pb(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .children(parts.into_iter().map(|p| div().flex_none().child(p)))
                            .child(div().flex_none().flex().child(button("said-sent", sent, Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| {
                                s.show_sent = !s.show_sent;
                                cx.notify();
                            }))))
                            .when(self.show_sent, |d| {
                                d.child(small(self.sent.clone()).flex_none().p(px(10.)).rounded(px(shape::radius())).bg(alpha(color::muted_foreground(), 0.08)).debug_selector(|| "said-sent-text".into()))
                            }),
                    )
                    .child(scroll::bar("said-answer-bar", self.answer_scroll.clone())),
            )
            .children(self.notice.clone().map(|t| body(t).px(px(16.)).text_color(color::destructive_fg())))
            .child(div().flex_none().px(px(16.)).pt(px(10.)).pb(px(16.)).flex().child(button("said-to-words", "Back to Transcript", Kind::Secondary, true).on_click(cx.listener(|s, _, _, cx| {
                s.show_answer = false;
                s.hush(cx);
                cx.notify();
            }))))
            .into_any_element()
    }
}

impl Render for Said {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let answer = self.answer.as_ref().filter(|_| self.show_answer);
        let title = if answer.is_some() { "Feedback" } else { TITLE };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(10.))
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(body(title).font_weight(FontWeight::SEMIBOLD))
                            .child(small(self.name.clone()).overflow_hidden().whitespace_nowrap().text_ellipsis()),
                    )
                    .child(icon_inline("said-close", "x", color::muted_foreground(), color::hover_on_page()).debug_selector(|| "said-close".into()).tip("Close", None).on_click(cx.listener(|s, _, window, cx| {
                        s.keep_word(window, cx);
                        cx.emit(SaidEvent::Close);
                    }))),
            )
            .child(match answer {
                Some(a) => self.answered(a, cx),
                None => self.transcript(cx),
            })
    }
}

// ---- the window's side ----

/// The pane a window has open.
pub struct SaidPane {
    pub(crate) said: Entity<Said>,
    _events: Subscription,
}

impl Workspace {
    /// Get Feedback, on the recording `block` of the note in front.
    pub(crate) fn get_feedback(&mut self, block: BlockId, cx: &mut Context<Self>) {
        if !get_feedback_on() {
            return;
        }
        let Some(note) = self.current else { return };
        let found = self.editor.read(cx).core.doc.blocks.iter().find(|b| b.id == block).and_then(|b| match &b.kind {
            BlockKind::Audio { src, .. } => Some((src.clone(), crate::clip_name::shown(b, src))),
            _ => None,
        });
        let Some((src, name)) = found else { return };
        let Some(file) = crate::recording::clip_file(&src) else {
            return self.editor.update(cx, |ed, cx| ed.show_notice(NO_SOUND.into(), cx));
        };
        self.close_said(cx);
        let locale = crate::settings::whisper_locale();
        let same = |s: &Said| s.note == note && s.src == src && s.locale == locale;
        let known = self.sh(cx).said.iter().find(|s| same(s.read(cx))).cloned();
        let said = known.unwrap_or_else(|| {
            let said = cx.new(|cx| Said::new(note, src, name.clone(), file, locale, cx));
            self.shared.update(cx, |sh, _| sh.said.push(said.clone()));
            said
        });
        let me = cx.entity_id();
        said.update(cx, |s, cx| {
            // Out of another window's pane, if it was in one.
            s.hush(cx);
            s.keep_typed(cx);
            (s.name, s.seat, s.edit) = (name, Some(me), None);
            cx.notify();
        });
        cx.defer(move |cx| crate::shared::for_other_windows(cx, me, |_, _, cx| cx.notify()));
        let events = cx.subscribe(&said, |ws, said, ev: &SaidEvent, cx| ws.said_event(said, *ev, cx));
        self.said = Some(SaidPane { said, _events: events });
        cx.notify();
    }

    fn said_event(&mut self, said: Entity<Said>, ev: SaidEvent, cx: &mut Context<Self>) {
        if said.read(cx).seat != Some(cx.entity_id()) {
            return;
        }
        match ev {
            SaidEvent::Close => self.close_said(cx),
            SaidEvent::Sounds => {
                self.pause_note_clips(cx);
                crate::video_window::hush(cx);
                self.hush_said(Some(&said), cx);
            }
            SaidEvent::Send => self.send_said(said, cx),
            SaidEvent::KeysBack => {
                // After this update: from within it the window can't be had.
                let Some(handle) = self.own_window else { return };
                let me = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = cx.update_window(handle, |_, window, cx| me.update(cx, |ws, cx| ws.refocus_editor(window, cx)));
                });
            }
        }
    }

    fn close_said(&mut self, cx: &mut Context<Self>) {
        let me = cx.entity_id();
        if let Some(p) = self.said.take() {
            p.said.update(cx, |s, cx| s.leave(me, cx));
            cx.notify();
        }
    }

    /// This window closed.
    pub(crate) fn drop_window_said(&mut self, cx: &mut App) {
        if let (Some(p), Some(me)) = (self.said.take(), self.me) {
            p.said.update(cx, |s, cx| s.leave(me, cx));
        }
    }

    /// The panes' sound stops, but `keep`'s.
    pub(crate) fn hush_said(&self, keep: Option<&Entity<Said>>, cx: &mut App) {
        for s in self.sh(cx).said.clone() {
            if Some(&s) != keep {
                s.update(cx, |s, cx| s.hush(cx));
            }
        }
    }

    /// Stop AI: what waits for Claude there doesn't any more. Whether
    /// anything did.
    pub(crate) fn stop_said(&self, cx: &mut App) -> bool {
        self.sh(cx).said.clone().into_iter().fold(false, |any, s| s.update(cx, |s, cx| s.stop_asking(cx)) | any)
    }

    /// The words, and the note as the AI may read it, to Claude.
    fn send_said(&mut self, said: Entity<Said>, cx: &mut Context<Self>) {
        if said.read(cx).waiting() {
            return;
        }
        // What's typed in the note goes along, in whichever pane it's open.
        self.flush_current(cx);
        let note = said.read(cx).note;
        let made = self.said_prompt(note, &said, cx);
        said.update(cx, |s, cx| match made {
            Ok(p) => s.send(p, cx),
            Err(why) => s.refuse(why, cx),
        });
    }

    fn said_prompt(&self, note: DocId, said: &Entity<Said>, cx: &App) -> Result<String, String> {
        use crate::ai_lock::OpenNote;
        let provider = self.chat.read(cx).provider;
        if provider != Provider::Claude {
            return Err(match provider {
                Provider::Nobody => "No assistant is chosen, so nothing was sent. Choose Claude Code in Settings \u{203A} AI.".into(),
                p => format!("Your assistant is {}, so nothing was sent. This feedback goes through Claude Code: choose it in Settings \u{203A} AI.", crate::app::provider_label(p)),
            });
        }
        let (title, body) = match crate::ai_lock::open_note_now(self.lib(cx), Some(note)) {
            OpenNote::Shown { title, markdown, .. } => (title, markdown),
            OpenNote::Locked => return Err(LOCKED.into()),
            OpenNote::None => return Err(NOTE_GONE.into()),
        };
        let code = format!("{:x}", learning_skills_core::block::random_block_id());
        Ok(said::prompt(&title, &body, &said.read(cx).words, &code))
    }

    /// The pane is this window's, and its note is open here with the
    /// recording still in it: only then it shows.
    fn said_note_open(&self, cx: &App) -> bool {
        let Some(s) = self.said.as_ref().map(|p| p.said.read(cx)) else { return false };
        let has = |ed: &Entity<crate::editor::Editor>| ed.read(cx).core.doc.blocks.iter().any(|b| matches!(&b.kind, BlockKind::Audio { src, .. } if *src == s.src));
        let mut open = std::iter::once((self.current, &self.editor)).chain(self.panes.parked.values().map(|p| (p.current, &p.editor)));
        s.seat == self.me && open.any(|(n, ed)| n == Some(s.note) && has(ed))
    }

    /// How wide the pane is in `window`: 0 when there's none.
    pub(crate) fn said_w(&self, window: &Window, cx: &App) -> f32 {
        if !self.said_note_open(cx) {
            return 0.;
        }
        let fit = self.fit();
        let side = if fit.sidebar { self.sidebar_w() } else { 0. };
        let right = if fit.list { self.right_w() } else { 0. };
        let ai = if fit.ai { self.agent_width_in() + 2. * crate::design::shape::sheet_gap() } else { 0. };
        (f32::from(window.viewport_size().width) - side - right - ai - crate::agent_panel::EDITOR_MIN_W).clamp(LEAST_W, W)
    }

    pub(crate) fn said_pane(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.said_w(window, cx);
        let said = self.said.as_ref()?.said.clone();
        if w == 0. {
            // Another note is open: it's silent, and comes back with its own.
            if said.read(cx).seat == self.me {
                said.update(cx, |s, cx| s.hush(cx));
            }
            return None;
        }
        Some(
            div()
                .id("said-pane")
                .debug_selector(|| "said-pane".into())
                .w(px(w))
                .flex_none()
                .h_full()
                .map(|d| if crate::flat::on() { d.bg(color::background()).border_color(color::flat_line()) } else { d.bg(color::said_surface()).border_color(color::panel_hairline()) })
                .border_l_1()
                .child(said)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "said_pane_tests.rs"]
pub(crate) mod tests;
