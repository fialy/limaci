//! What's said out loud: a quiz's turns (`quiz`), whole, in Apple's system
//! voice on this Mac (`learning_skills_speech::Speaker`). No other answer is
//! spoken (the owner, 2026-12-30). How a reply becomes sentences is
//! `learning_skills_core::format::spoken`; the panel shows all of it.
//!
//! - In the reply's language when a voice is installed for it; the
//!   closing line in Dutch or English (`the_rest_in`).
//! - Stopped by ⌘. and Esc (`Chat::stop`), the mic (barge-in), a new
//!   message, and another chat.

use learning_skills_core::format::spoken::{QUIZ_CHARS, SpokenReply};

/// What says text aloud: the system's voice, or the tests' recorder.
pub trait Speak {
    fn say(&mut self, text: &str, language: Option<&str>);
    fn stop(&mut self);
    /// Still saying something (queued sentences included).
    fn is_speaking(&self) -> bool;
    /// The language `text` is in ("en", "nl"), if it can be told.
    fn language_of(&self, text: &str) -> Option<String>;
}

/// The app's voice: one, for the one chat.
pub struct Voice {
    speaker: Box<dyn Speak>,
    /// The spoken turn's reply, while one is said.
    turn: Option<Turn>,
    /// Something was said since the last stop.
    spoke: bool,
    /// What was heard, in tests: "say en: …" and "stop".
    #[cfg(test)]
    pub(crate) heard: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl Voice {
    pub fn new() -> Self {
        #[cfg(test)]
        {
            let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            Voice { speaker: Box::new(Recorder(heard.clone())), turn: None, spoke: false, heard }
        }
        #[cfg(not(test))]
        Voice { speaker: Box::new(SystemVoice(None)), turn: None, spoke: false }
    }

    /// Saying something now, or about to (a spoken turn is under way).
    pub fn speaking(&self) -> bool {
        self.turn.is_some() || (self.spoke && self.speaker.is_speaking())
    }

    /// A quiz's turn starts, said whole up to `QUIZ_CHARS` characters:
    /// anything still being said stops.
    pub fn begin(&mut self) {
        self.stop();
        self.turn = Some(Turn { reply: SpokenReply::whole(QUIZ_CHARS), language: None });
    }

    /// Stop speaking, and say nothing more of this turn. Whether anything
    /// was being said.
    pub fn stop(&mut self) -> bool {
        let was = self.speaking();
        self.turn = None;
        if self.spoke {
            self.speaker.stop();
            self.spoke = false;
        }
        was
    }

    /// The reply's text so far, since the last tool call.
    pub fn text(&mut self, segment: &str) {
        if let Some(t) = &mut self.turn {
            let said = t.reply.update(segment);
            self.say(said);
        }
    }

    /// A tool call came after `segment`.
    pub fn tool(&mut self, segment: &str) {
        if let Some(t) = &mut self.turn {
            let said = t.reply.tool_call(segment);
            self.say(said);
        }
    }

    /// The reply ended with `segment` (since the last tool call; empty if
    /// it ended on one).
    pub fn finish(&mut self, segment: &str) {
        if let Some(mut t) = self.turn.take() {
            let said = t.reply.finish(segment);
            self.turn = Some(t);
            self.say(said);
            // What's queued goes on being said.
            self.turn = None;
        }
    }

    /// Say `sentences` of the turn: in its language, told from the first
    /// sentence it can be told from; the closing line in that language
    /// when it's written in it (Dutch, English), else in English.
    fn say(&mut self, sentences: Vec<String>) {
        let Some(t) = &mut self.turn else { return };
        for s in sentences {
            if s == learning_skills_core::format::spoken::THE_REST {
                let (line, language) = learning_skills_core::format::spoken::the_rest_in(t.language.as_deref());
                self.speaker.say(line, Some(language));
            } else {
                if t.language.is_none() {
                    t.language = self.speaker.language_of(&s);
                }
                self.speaker.say(&s, t.language.as_deref());
            }
            self.spoke = true;
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Voice::new()
    }
}

/// Apple's voice, made when first needed.
#[cfg_attr(test, allow(dead_code))]
struct SystemVoice(Option<learning_skills_speech::Speaker>);

impl Speak for SystemVoice {
    fn say(&mut self, text: &str, language: Option<&str>) {
        if self.0.is_none() {
            self.0 = learning_skills_speech::Speaker::new().ok();
        }
        if let Some(s) = &self.0 {
            s.speak(text, language);
        }
    }

    fn stop(&mut self) {
        if let Some(s) = &self.0 {
            s.stop();
        }
    }

    fn is_speaking(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.is_speaking())
    }

    fn language_of(&self, text: &str) -> Option<String> {
        learning_skills_speech::language_of(text)
    }
}

/// Tests: what would be said, written down. Dutch is told by a few
/// words, English otherwise.
#[cfg(test)]
struct Recorder(std::rc::Rc<std::cell::RefCell<Vec<String>>>);

#[cfg(test)]
impl Speak for Recorder {
    fn say(&mut self, text: &str, language: Option<&str>) {
        self.0.borrow_mut().push(format!("say {}: {text}", language.unwrap_or("-")));
    }

    fn stop(&mut self) {
        self.0.borrow_mut().push("stop".into());
    }

    fn is_speaking(&self) -> bool {
        self.0.borrow().last().is_some_and(|l| l.starts_with("say"))
    }

    fn language_of(&self, text: &str) -> Option<String> {
        let dutch = ["een ", "het ", "Ja", " is ook"].iter().any(|w| text.contains(w));
        let french = text.contains(" est un");
        Some(if dutch { "nl" } else if french { "fr" } else { "en" }.into())
    }
}

/// A spoken turn's reply, and the language it's said in (told from its
/// first sentence).
struct Turn {
    reply: SpokenReply,
    language: Option<String>,
}

#[cfg(test)]
#[path = "spoken_tests.rs"]
mod tests;
