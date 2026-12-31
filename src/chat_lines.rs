//! The AI chat's own small lines (the owner, 2026-12-30: "what is all of
//! this"): which saved ones aren't drawn, the words for why Live ended, and
//! the one notice that another AI gets the chat, above the message field.
//! Only drawing: a chat's lines stay as they're saved, hidden or not.

use crate::agent_panel::Line;
use crate::app::{Provider, Workspace};
use crate::chat::Chat;
use crate::design::{color, shape};
use crate::persistence;
use gpui::*;

/// The notice when the same kind of AI answered on this Mac before (a
/// model of Ollama's here, and now a cloud one, or one elsewhere).
const LEAVES: &str = "This chat leaves your Mac when you send.";

/// How a recognizer's error begins, as `learning_skills_speech` gives it.
pub(crate) const HEARD_WRONG: &str = "(recognition error:";
const HEARD_NOTHING: &str = "(recognition error: No speech detected)";

/// What a recording's error says; its own text is behind Copy Details.
pub(crate) const RECORDING_STOPPED: &str = "Writing down what you say stopped. Press the microphone to try again.";

// Why Live ended, when he didn't turn it off there.
pub(crate) const LIVE_LOCKED: &str = "Live is off, because a note was locked from AI.";
pub(crate) const LIVE_ELSEWHERE: &str = "Live is off, because it was turned off in another window.";
pub(crate) const LIVE_CANT_LISTEN: &str = "Live is off, because listening couldn\u{2019}t start again. Press the microphone to try again.";
pub(crate) const LIVE_DEAF: &str = "Live is off, because listening stopped working. Press the microphone to try again.";
pub(crate) const LIVE_CLOSED: &str = "Live is off, because Claude Code closed. Press the microphone to start again.";
pub(crate) const LIVE_SWITCHED: &str = "Live is off, because you chose another AI.";
/// Live's first press, while macOS asks.
pub(crate) const NOT_ALLOWED_YET: &str = "Limaci can\u{2019}t hear you yet. Allow the microphone and speech recognition in System Settings, then press the microphone again.";
/// Said in Live with no Claude Code to give it to.
pub(crate) const LIVE_NOT_SENT: &str = "This wasn\u{2019}t sent, because Live lost Claude Code. Turn Live off and on, then say it again.";

// macOS doesn't let Apple's recognizer listen while Dictation and Siri are
// both off, as they are on a new account: said where it was to listen, with
// Open Settings under it (`dictation_off`).
pub(crate) const LIVE_DICTATION_OFF: &str = "Live is off, because Dictation is off on this Mac. Turn it on in System Settings \u{203A} Keyboard \u{203A} Dictation, then press the microphone again.";
pub(crate) const RECORDING_DICTATION_OFF: &str = "Limaci can\u{2019}t write down what you say, because Dictation is off on this Mac. Turn it on in System Settings \u{203A} Keyboard \u{203A} Dictation, then press the microphone again.";
pub(crate) const HELD_DICTATION_OFF: &str = "Limaci can\u{2019}t hear you, because Dictation is off on this Mac. Turn it on in System Settings \u{203A} Keyboard \u{203A} Dictation, then hold the keys again.";
pub(crate) const QUIZ_DICTATION_OFF: &str = "The quiz can\u{2019}t hear you, because Dictation is off on this Mac. Turn it on in System Settings \u{203A} Keyboard \u{203A} Dictation, then start the quiz again.";
/// The Keyboard page of System Settings, which has Dictation.
pub(crate) const KEYBOARD_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";

/// `line` says that Dictation is off.
pub(crate) fn dictation_off(line: &str) -> bool {
    [LIVE_DICTATION_OFF, RECORDING_DICTATION_OFF, HELD_DICTATION_OFF, QUIZ_DICTATION_OFF].iter().any(|l| line.starts_with(l))
}

/// Recognizer errors in a row, with nothing heard between them, that end
/// Live: one alone passes.
pub(crate) const DEAF_AFTER: u8 = 3;
/// Only an error this soon after its recognizer started counts.
pub(crate) const QUICK_ERROR: std::time::Duration = std::time::Duration::from_secs(10);
/// How long Live waits after an error before it listens again.
pub(crate) const AFTER_AN_ERROR: std::time::Duration = std::time::Duration::from_secs(1);

/// `why` Live ended, and that `field`'s words are still there, if it has any.
pub(crate) fn with_words_left(why: &str, field: &str) -> String {
    if field.trim().is_empty() { why.to_string() } else { format!("{why} Your words are still in the text field.") }
}

/// Live's recognizer didn't start again: the real reason, if it's one he
/// can do something about.
pub(crate) fn cant_listen(e: &crate::mic::MicError) -> String {
    if e.plain == crate::app::MIC_FAILED && !e.details.contains("NotAuthorized") { LIVE_CANT_LISTEN.into() } else { format!("Live is off. {}", e.plain) }
}

/// A saved line that isn't drawn: it only said what he had just done, or
/// what the notice says now. No space is left for it.
pub(crate) fn hidden(l: &Line) -> bool {
    let Line::System(t) = l else { return false };
    t == "live session stopped" || t == HEARD_NOTHING || (t.starts_with("Live started, with ") && t.ends_with('.')) || (t.starts_with("This chat so far goes to ") && t.ends_with(" with your next message."))
}

/// What's sent as the chat so far (`agent_panel::trim_turns`).
fn is_sent(l: &Line) -> bool {
    matches!(l, Line::User(_)) || matches!(l, Line::Assistant(t) if !t.is_empty())
}

/// An AI a chat goes to, and whether it answers on this Mac (`None`: it
/// can't be told). Only Ollama can do both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    ai: Provider,
    here: Option<bool>,
}

impl Place {
    /// `ai`, as it's set now.
    pub fn now(ai: Provider) -> Place {
        let here = match ai {
            Provider::Ollama => crate::ollama_where::on_this_mac(),
            // (No other address is ever asked: `local_ai::agent`.)
            Provider::Local => Some(true),
            Provider::Claude | Provider::OpenRouter | Provider::Nobody => Some(false),
        };
        Place { ai, here }
    }

    /// With this one having had a chat, it's no news to `to`: the same
    /// kind, and it doesn't leave this Mac only now. What can't be told
    /// counts as the worse: `self` may have been here, `to` elsewhere.
    fn covers(self, to: Place) -> bool {
        self.ai == to.ai && (self.here == Some(false) || to.here == Some(true))
    }

    /// As kept in `meta`; `None`: it can't be told, nothing is kept.
    fn kept(self) -> Option<&'static str> {
        match (self.ai, self.here?) {
            (Provider::Ollama, true) => Some("ollama here"),
            (Provider::Ollama, false) => Some("ollama away"),
            (ai, _) => Some(crate::assistants::key(ai)),
        }
    }

    fn read(kept: &str) -> Option<Place> {
        let all = [(Provider::Claude, false), (Provider::OpenRouter, false), (Provider::Local, true), (Provider::Ollama, true), (Provider::Ollama, false)];
        all.into_iter().map(|(ai, here)| Place { ai, here: Some(here) }).find(|p| p.kept() == Some(kept))
    }
}

/// Which AI last got a chat: kept while it's open, and in `meta` for the
/// next launch, by kind alone, with "on this Mac" or not
/// (`persistence::chat_last_ai`). Never synced.
#[derive(Default)]
pub(crate) struct Got {
    by: Option<Place>,
    /// `by` isn't in `meta` yet: the chat had no number.
    unsaved: bool,
    /// Asked, and nothing has come back yet.
    asked: Option<Place>,
    /// Asked last, whether or not anything came back.
    tried: Option<Place>,
    /// Who has all of it can't be said: nothing is kept for a saved chat,
    /// or another AI was asked since. The notice shows, whoever is chosen.
    unknown: bool,
}

impl Got {
    /// Chat `id`'s; a new chat's for `None`.
    pub fn of(id: Option<i64>) -> Got {
        let by = id.and_then(persistence::chat_last_ai).and_then(|kept| Place::read(&kept));
        Got { by, unknown: id.is_some() && by.is_none(), ..Got::default() }
    }
}

impl Chat {
    /// A message is on its way to `p`, with the chat. The one that had it
    /// before misses this question, whatever comes back.
    pub(crate) fn asks(&mut self, p: Provider) {
        self.where_was_said(p);
        let to = Place::now(p);
        match self.got.by {
            Some(by) if by.ai != p => self.nobody_has_it_all(),
            // The same kind, here and elsewhere: all of it was here, even
            // if nothing comes back now.
            Some(by) if by != to => self.goes_by(Place { ai: p, here: Some(true) }),
            _ => {}
        }
        self.got.asked = Some(to);
        self.got.tried = Some(to);
    }

    /// `p` is asked in Live without the chat so far, which its session
    /// began without: if another AI had that, it still goes to `p` with a
    /// typed message, and what `p` answers now is new to the other.
    pub(crate) fn asks_alone(&mut self, p: Provider) {
        if self.is_news_to(p) {
            // (What `p` says isn't the answer another is still asked for.)
            self.where_was_said(p);
            self.got.asked = None;
            self.nobody_has_it_all();
        } else {
            self.asks(p);
        }
    }

    /// The panel said where the text goes, until this message.
    fn where_was_said(&self, p: Provider) {
        if !self.phone_asks {
            crate::where_goes::sent_to(p);
        }
    }

    fn nobody_has_it_all(&mut self) {
        let kept = self.got.by.take().is_some();
        self.got.unknown = true;
        if let Some(id) = self.current_chat.filter(|_| kept) {
            persistence::forget_chat_last_ai(id);
        }
    }

    /// Something came back: it did get there.
    pub(crate) fn it_got_there(&mut self) {
        let Some(p) = self.got.asked.take() else { return };
        self.got.unknown = false;
        self.goes_by(p);
    }

    /// `p` has the chat: kept, in `meta` too.
    fn goes_by(&mut self, p: Place) {
        if self.got.by.replace(p) == Some(p) && !self.got.unsaved {
            return;
        }
        self.got.unsaved = true;
        if let Some(id) = self.current_chat {
            self.got_is_saved(id);
        }
    }

    /// The question is over, answered or not.
    pub(crate) fn asked_no_more(&mut self) {
        self.got.asked = None;
    }

    /// The chat was saved, now with a number, `id`.
    pub(crate) fn got_is_saved(&mut self, id: i64) {
        if std::mem::take(&mut self.got.unsaved)
            && let Some(kept) = self.got.by.and_then(Place::kept)
        {
            persistence::set_chat_last_ai(id, kept);
        }
    }

    /// The chosen AI, if it would get lines with the next message that
    /// another one got last. Not known who did: it's said too.
    pub(crate) fn also_gets(&self) -> Option<Provider> {
        let to = self.provider;
        (to != Provider::Nobody && self.is_news_to(to)).then_some(to)
    }

    /// `also_gets`, and it's the kind of AI that had the chat on this Mac:
    /// its name alone would say nothing.
    fn leaves_this_mac(&self) -> bool {
        let last = self.got.by.or(self.got.tried).filter(|_| !self.got.unknown);
        last.is_some_and(|last| last.ai == self.provider) && self.also_gets().is_some()
    }

    fn is_news_to(&self, to: Provider) -> bool {
        let cut = self.cut_at().min(self.agent_log.len());
        if !self.agent_log[cut..].iter().any(is_sent) {
            return false;
        }
        let to = Place::now(to);
        if self.got.asked.is_some_and(|asked| asked == to || asked.covers(to)) {
            return false;
        }
        match self.got.by {
            Some(by) => !by.covers(to),
            // Begun here, nobody has had it but the one asked in vain.
            None => self.got.unknown || self.got.tried.is_some_and(|tried| !tried.covers(to)),
        }
    }
}

/// The notice's words, if it's shown.
pub(crate) fn notice(ws: &Workspace, cx: &App) -> Option<String> {
    let chat = ws.chat.read(cx);
    if chat.leaves_this_mac() {
        return Some(LEAVES.into());
    }
    let name = match chat.also_gets()? {
        Provider::Local => crate::local_ai::program_name(&ws.ai_header.local_host).unwrap_or(crate::local_ai::ANY_NAME),
        // Its name alone would sound like this Mac.
        Provider::Ollama if crate::ollama_where::goes() == crate::ollama_where::Goes::Cloud => crate::settings::OLLAMA_CLOUD,
        p => crate::helper_check::provider_name(p),
    };
    Some(format!("{name} also gets this chat when you send."))
}

/// The notice, right above the message field's box.
pub(crate) fn notice_view(ws: &Workspace, cx: &App) -> Option<AnyElement> {
    let words = SharedString::from(notice(ws, cx)?);
    let said = words.to_string();
    Some(
        div()
            .id("chat-also-gets")
            .debug_selector(|| "chat-also-gets".into())
            .role(Role::Group)
            // VoiceOver says it when it appears, wherever he is.
            .a11y_synthetic_children(move |b| {
                let mut n = accesskit::Node::new(Role::Label);
                n.set_value(said);
                n.set_live(accesskit::Live::Polite);
                b.push_child(b.synthetic_node_id("words"), n);
            })
            .mx(px(16.))
            .mb(px(7.))
            .text_size(px(shape::ui_small()))
            .line_height(px(16.))
            .text_color(color::muted_foreground())
            .child(words)
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "chat_lines_tests.rs"]
mod tests;
