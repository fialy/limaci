//! The composer's mic: what it has heard, in the composer. A recognizer's
//! last words come after its button is let go (with Whisper, seconds
//! after), when more may be typed, sent or said already: each dictation's
//! words keep their own place.

use learning_skills_speech::{Recognizer, Transcript};
use std::time::Duration;

/// How long Apple's older recognizer is kept for its last words: let go
/// of before, it's cancelled and they never come.
pub(crate) const LAST_WORDS_KEPT: Duration = Duration::from_secs(3);

/// What a dictation needs of its recognizer (tests: a stand-in).
pub trait Hears {
    /// The microphone closes now; the last words still come.
    fn stop(&self);
    /// How long they're waited for.
    fn last_words(&self) -> Duration;
    /// Whisper: they take seconds.
    fn is_whisper(&self) -> bool;
    /// Let go of, it's cancelled, and says no more (Apple's older one).
    fn ends_when_let_go(&self) -> bool;
}

impl Hears for Recognizer {
    fn stop(&self) {
        Recognizer::stop(self);
    }

    fn last_words(&self) -> Duration {
        if Hears::ends_when_let_go(self) { LAST_WORDS_KEPT } else { crate::voice_commands::last_words(self) }
    }

    fn is_whisper(&self) -> bool {
        Recognizer::is_whisper(self)
    }

    fn ends_when_let_go(&self) -> bool {
        !Recognizer::is_whisper(self) && !self.is_analyzer()
    }
}

/// A dictation's recognizer: listening, or stopped and kept until its last
/// words are in or were waited for long enough.
pub struct Listening {
    pub(crate) id: u64,
    /// (None in most tests.)
    pub(crate) rec: Option<Box<dyn Hears>>,
    pub(crate) rx: async_channel::Receiver<Transcript>,
}

impl Listening {
    /// Its last words were waited for long enough. One that's cancelled by
    /// it isn't heard any more: that it was isn't said as a failure.
    pub(crate) fn give_up(self) {
        if self.rec.as_ref().is_some_and(|r| r.ends_when_let_go()) {
            self.rx.close();
        }
    }
}

/// One dictation's words.
#[derive(Debug, Default)]
struct Part {
    id: u64,
    text: String,
    /// How many of its words are in `before` already.
    skip: usize,
    /// Its last words may still come.
    open: bool,
}

impl Part {
    fn shown(&self) -> String {
        if self.skip == 0 { self.text.clone() } else { self.text.split_whitespace().skip(self.skip).collect::<Vec<_>>().join(" ") }
    }
}

/// The dictations in the composer, since the mic was first pressed on
/// what was there.
#[derive(Debug, Default)]
pub struct Dictations {
    last: u64,
    /// What the composer held before them, or holds since it was changed.
    before: String,
    parts: Vec<Part>,
    /// Return was pressed: it's sent once the last words are in.
    pub(crate) send: bool,
    /// The composer's text then, and with the words heard since: changed
    /// since, it isn't sent by itself.
    pub(crate) send_as: String,
    /// The note open then: with another, it waits for Return again.
    pub(crate) send_on: Option<learning_skills_core::DocId>,
    /// The recognizer's last words are waited for, and it's shown
    /// (Whisper, whose take seconds, and Apple's older one).
    pub(crate) slow: bool,
    /// `before` has words that were heard.
    recorded: bool,
    /// `before` has nothing but words that were heard, unchanged.
    pure: bool,
}

impl Dictations {
    fn shown(&self) -> String {
        let parts = self.parts.iter().map(Part::shown);
        std::iter::once(self.before.clone()).chain(parts).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// The composer's text was changed to `text`: it stays, with the words
    /// in it, and what still comes goes after it.
    fn changed(&mut self, text: &str) {
        // Another look at it before it goes.
        self.send = false;
        self.recorded = self.heard_words() && !text.trim().is_empty();
        self.pure = false;
        self.before = text.trim_end().to_string();
        self.parts.retain(|p| p.open);
        for p in &mut self.parts {
            p.skip = p.text.split_whitespace().count();
        }
    }

    /// A dictation starts, the composer holding `text`: its number.
    pub fn start(&mut self, text: String) -> u64 {
        self.start_after("", text)
    }

    /// `start` in Live, where `waiting` may wait in the composer to go.
    pub fn start_after(&mut self, waiting: &str, text: String) -> u64 {
        self.last += 1;
        self.send = false;
        if !self.waiting() {
            self.pure = self.unchanged(waiting, &text);
            self.recorded = self.heard_words() && !text.trim().is_empty();
            self.before = text;
            self.parts.clear();
        } else if text != self.shown() {
            self.changed(&text);
        }
        self.parts.push(Part { id: self.last, open: true, ..Part::default() });
        self.last
    }

    /// Dictation `id` heard `words` (`end`: its last): the composer's new
    /// text, it holding `text` now. None: it has been sent.
    pub fn heard(&mut self, id: u64, words: &str, end: bool, text: &str) -> Option<String> {
        let at = self.parts.iter().position(|p| p.id == id)?;
        let old = self.shown();
        let typed = match text.strip_prefix(&old) {
            Some(typed) => typed.to_string(),
            None => {
                self.changed(text);
                String::new()
            }
        };
        // `changed` may have dropped finished ones before it.
        let at = self.parts.iter().position(|p| p.id == id).unwrap_or(at);
        let part = self.parts.get_mut(at)?;
        // A last word that's nothing takes back nothing.
        if !end || !words.trim().is_empty() {
            part.text = words.trim().to_string();
        }
        part.open = !end;
        let new = self.shown();
        // What was typed after it stays.
        Some(match () {
            _ if typed.is_empty() => new,
            _ if old.is_empty() && !new.is_empty() => format!("{new} {}", typed.trim_start()),
            _ => format!("{new}{typed}"),
        })
    }

    /// `heard` in Live: whatever was changed since stays, and the new words
    /// come after it.
    pub fn heard_after(&mut self, id: u64, words: &str, end: bool, text: &str) -> Option<String> {
        if self.parts.iter().any(|p| p.id == id) && text.trim_end() != self.shown().trim_end() {
            self.changed(text);
        }
        // A last word that's nothing takes back nothing.
        let had = self.parts.iter().find(|p| p.id == id).map(|p| p.text.clone()).unwrap_or_default();
        let words = if end && words.trim().is_empty() { had.as_str() } else { words };
        let text = self.shown();
        self.heard(id, words, end, &text)
    }

    /// What's in the composer is only what was heard, unchanged.
    pub fn only_heard(&self, text: &str) -> bool {
        self.before.trim().is_empty() && self.heard_words() && text.trim() == self.shown().trim()
    }

    /// What's in the composer is `waiting` (words that wait there to go),
    /// then only what was heard, by one recognizer after another.
    pub fn unchanged(&self, waiting: &str, text: &str) -> bool {
        (self.pure || self.before.trim() == waiting.trim()) && self.heard_words() && text.trim() == self.shown().trim()
    }

    /// Dictation `id` says nothing more.
    pub fn end(&mut self, id: u64) {
        self.parts.iter_mut().filter(|p| p.id == id).for_each(|p| p.open = false);
    }

    /// Something was heard, and not sent since.
    pub fn heard_words(&self) -> bool {
        self.recorded || self.parts.iter().any(|p| !p.text.is_empty())
    }

    /// Dictation `id`'s words may still be in the composer, or come.
    pub fn has(&self, id: u64) -> bool {
        self.parts.iter().any(|p| p.id == id)
    }

    /// Last words are still to come.
    pub fn waiting(&self) -> bool {
        self.parts.iter().any(|p| p.open)
    }

    /// The composer was sent: what still comes isn't put in.
    pub fn sent(&mut self) {
        self.before.clear();
        self.recorded = false;
        self.parts.clear();
        self.send = false;
    }
}

#[cfg(test)]
#[path = "dictation_tests.rs"]
mod tests;
