//! Push-to-talk and the local voice commands (ai-control-voice.md,
//! step 4). Hold ⌥Space in the app and talk; let go and what you said
//! goes where Settings, AI says (`Target`): to the AI, as a spoken message,
//! or into the note at the cursor, as typed text. An utterance that's
//! wholly one of `PHRASES` runs that command here instead, with no AI and
//! no trust check (`run_command` with `By::User`).
//!
//! A mic that's on is always shown: the pill near the caret (`pill`), or
//! the AI panel's own in the panel.

use crate::app::Workspace;

/// Where push-to-talk goes. The composer's mic always talks to the AI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Ai,
    Note,
}

impl Target {
    pub fn to_meta(self) -> &'static str {
        match self {
            Target::Ai => "ai",
            Target::Note => "note",
        }
    }

    pub fn from_meta(v: Option<&str>) -> Self {
        if v == Some("note") { Target::Note } else { Target::Ai }
    }
}

/// Where push-to-talk goes, as saved.
pub const TARGET_KEY: &str = "voice.ptt_target";

pub fn target() -> Target {
    Target::from_meta(crate::persistence::read_meta(TARGET_KEY).as_deref())
}

/// The phrases (English and Dutch), the command each runs, and the
/// notice shown when it does.
pub const PHRASES: &[(&str, &str, &str)] = &[
    ("new note", "note.new", "New note"),
    ("nieuwe notitie", "note.new", "New note"),
    ("next tab", "tab.next", "Next tab"),
    ("volgende tab", "tab.next", "Next tab"),
    ("previous tab", "tab.previous", "Previous tab"),
    ("vorige tab", "tab.previous", "Previous tab"),
    ("close tab", "tab.close", "Tab closed"),
    ("tab sluiten", "tab.close", "Tab closed"),
    ("go back", "nav.back", "Back"),
    ("terug", "nav.back", "Back"),
    ("stop", "ai.stop", "Stopped"),
    ("stoppen", "ai.stop", "Stopped"),
    ("search", "search.open", "Search"),
    ("zoeken", "search.open", "Search"),
    ("quiz me", "study.quiz_voice", "Quiz me out loud"),
    ("overhoor me", "study.quiz_voice", "Quiz me out loud"),
];

/// Undo, in dictate mode only: people fix dictation that way.
pub const UNDO_PHRASES: &[&str] = &["undo", "ongedaan maken"];

/// What an utterance is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// A command to run here, and its notice.
    Command { id: &'static str, notice: &'static str },
    /// Undo in the note (dictate mode).
    Undo,
    /// Words: to the AI or into the note.
    Text(String),
    Nothing,
}

/// `s` lowercased, with only letters, digits and single spaces: how a
/// whole utterance is compared with a phrase.
pub fn plain(s: &str) -> String {
    let kept: String = s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What `utterance` is, said with push-to-talk going to `target`: a
/// phrase only when it's the whole utterance.
pub fn heard(utterance: &str, target: Target) -> Heard {
    let p = plain(utterance);
    if p.is_empty() {
        return Heard::Nothing;
    }
    if target == Target::Note && UNDO_PHRASES.contains(&p.as_str()) {
        return Heard::Undo;
    }
    match PHRASES.iter().find(|(phrase, _, _)| *phrase == p) {
        Some(&(_, id, notice)) => Heard::Command { id, notice },
        None => Heard::Text(utterance.trim().to_string()),
    }
}

/// How long after ⌥Space is let go the recognizer's last words are
/// waited for, before what was heard so far is used.
pub const LAST_WORDS: std::time::Duration = std::time::Duration::from_millis(1500);

/// The same with Whisper, which hears the end once more, and may still be
/// loading: its final always comes, so this is only if something is stuck.
pub(crate) const LAST_WORDS_WHISPER: std::time::Duration = std::time::Duration::from_secs(20);

/// How long `rec`'s last words are waited for.
pub(crate) fn last_words(rec: &learning_skills_speech::Recognizer) -> std::time::Duration {
    if rec.is_whisper() { LAST_WORDS_WHISPER } else { LAST_WORDS }
}

/// Push-to-talk, in a window.
#[derive(Default)]
pub struct Ptt {
    pub(crate) on: bool,
    pub(crate) target: Target,
    /// What's been heard so far (shown in the pill).
    pub(crate) text: String,
    /// ⌥Space was let go: the recognizer's last words end it.
    pub(crate) released: bool,
    rec: Option<learning_skills_speech::Recognizer>,
    /// Which one this is, so an older one's last words or timer don't end it.
    pub(crate) id: u64,
    /// Let go, their last words still to come when the next one began.
    pub(crate) earlier: Vec<Earlier>,
    /// Where it was let go.
    place: Place,
}

/// The open note and its selection.
type Place = (Option<learning_skills_core::DocId>, Option<learning_skills_core::editor::Sel>);

/// A push-to-talk let go, its last words still to come.
pub(crate) struct Earlier {
    id: u64,
    target: Target,
    text: String,
    place: Place,
}

impl Workspace {
    /// ⌥Space held: the mic opens (a repeat while it's held does nothing).
    pub(crate) fn push_to_talk(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if self.ptt.on && !self.ptt.released {
            return;
        }
        let mut earlier = std::mem::take(&mut self.ptt.earlier);
        if self.ptt.on {
            earlier.push(Earlier { id: self.ptt.id, target: self.ptt.target, text: std::mem::take(&mut self.ptt.text), place: self.ptt.place });
        }
        // You talk: it stops talking; a quiz's mic gives way.
        self.stop_speaking(cx);
        self.quiz_ear.close();
        self.ptt = Ptt { on: true, target: target(), id: self.ptt.id + 1, earlier, ..Ptt::default() };
        #[cfg(not(test))]
        self.ptt_open_mic(window, cx);
        #[cfg(test)]
        let _ = window;
        cx.notify();
    }

    /// The mic itself: words heard so far go in the pill; its last ones
    /// after the key is let go end it.
    #[cfg(not(test))]
    fn ptt_open_mic(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        let (rec, rx) = match self.listen(cx) {
            Ok(pair) => pair,
            Err(e) => {
                self.ptt_off();
                self.chat.update(cx, |c, cx| c.push_error(&e.plain, "Push-to-talk", e.details, cx));
                return;
            }
        };
        self.ptt.rec = Some(rec);
        let id = self.ptt.id;
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(t) = rx.recv().await {
                let go = this.update_in(cx, |ws, window, cx| ws.ptt_transcript(id, t, window, cx)).unwrap_or(false);
                if !go {
                    break;
                }
            }
        })
        .detach();
    }

    /// A key let go: Space ends push-to-talk.
    pub(crate) fn push_to_talk_released(&mut self, key: &str, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if !self.ptt.on || self.ptt.released || key != "space" {
            return;
        }
        self.ptt.released = true;
        self.ptt.place = self.ptt_place(cx);
        match &self.ptt.rec {
            // The recognizer's last words end it, or after `last_words`
            // what was heard so far.
            Some(rec) => {
                rec.stop();
                let (wait, id) = (last_words(rec), self.ptt.id);
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update_in(cx, |ws, window, cx| ws.ptt_ended(id, window, cx));
                })
                .detach();
            }
            // Ended already (or the tests' stand-in): now.
            None => {
                let heard = std::mem::take(&mut self.ptt.text);
                self.ptt_heard(heard, window, cx);
            }
        }
        cx.notify();
    }

    /// Push-to-talk ended with `utterance`: a command runs, or the words
    /// go to the AI or the note.
    pub(crate) fn ptt_heard(&mut self, utterance: String, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        let (target, place) = (self.ptt.target, self.ptt.place);
        self.ptt_off();
        self.ptt_do(utterance, target, place, window, cx);
    }

    fn ptt_place(&self, cx: &gpui::App) -> Place {
        (self.current, self.editor.read(cx).core.sel)
    }

    /// No push-to-talk now; earlier ones' last words may still come.
    fn ptt_off(&mut self) {
        self.ptt = Ptt { id: self.ptt.id, earlier: std::mem::take(&mut self.ptt.earlier), ..Ptt::default() };
    }

    /// What push-to-talk `id` heard so far; false once it's done with.
    pub(crate) fn ptt_transcript(&mut self, id: u64, t: learning_skills_speech::Transcript, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> bool {
        let now = self.ptt.on && self.ptt.id == id;
        let text = if now { Some(&mut self.ptt.text) } else { self.ptt.earlier.iter_mut().find(|e| e.id == id).map(|e| &mut e.text) };
        let Some(text) = text else { return false };
        if !t.text.starts_with("(recognition error:") {
            *text = t.text;
        } else if t.is_final && learning_skills_speech::is_dictation_off(&t.text) {
            let why = crate::chat_lines::HELD_DICTATION_OFF;
            self.chat_notice(why.into(), cx);
            if !self.fit().ai {
                self.editor.update(cx, |ed, cx| ed.show_notice(why.into(), cx));
            }
        } else if t.is_final && !t.text.contains("No speech") && self.ptt.rec.as_ref().filter(|_| now).map_or_else(|| crate::settings::speech_engine() == crate::settings::SpeechEngine::Whisper, |r| r.is_whisper()) {
            self.chat.update(cx, |c, cx| c.push_error(crate::app::MIC_FAILED, "Push-to-talk", t.text, cx));
        }
        cx.notify();
        if t.is_final {
            if now {
                self.ptt.rec = None;
            }
            self.ptt_ended(id, window, cx);
        }
        !t.is_final
    }

    /// Push-to-talk `id`'s last words are in, or were waited for long
    /// enough: if it was let go, what it heard is used.
    pub(crate) fn ptt_ended(&mut self, id: u64, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if self.ptt.on && self.ptt.id == id {
            if self.ptt.released {
                let heard = std::mem::take(&mut self.ptt.text);
                self.ptt_heard(heard, window, cx);
            }
        } else if let Some(at) = self.ptt.earlier.iter().position(|e| e.id == id) {
            let e = self.ptt.earlier.remove(at);
            self.ptt_do(e.text, e.target, e.place, window, cx);
        }
    }

    /// `place`: where it was let go, seconds ago with Whisper.
    fn ptt_do(&mut self, utterance: String, target: Target, place: Place, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        cx.notify();
        let heard = heard(&utterance, target);
        // Another note is open by now: nothing of it is changed.
        if target == Target::Note && place.0 != self.current {
            match heard {
                Heard::Undo => return,
                Heard::Text(t) => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(t));
                    let said = "You opened another note, so the words are copied: paste them where they should go.";
                    return self.editor.update(cx, |ed, cx| ed.show_notice(said.into(), cx));
                }
                _ => {}
            }
        }
        match heard {
            Heard::Nothing => {}
            Heard::Command { id, notice } => {
                let _ = self.run_command(id, &serde_json::Value::Null, crate::app::commands::By::User, window, cx);
                self.editor.update(cx, |ed, cx| ed.show_notice(notice.into(), cx));
            }
            Heard::Undo => self.editor.update(cx, |ed, cx| ed.undo_dictated(cx)),
            Heard::Text(t) => match target {
                Target::Ai => {
                    if !self.fit().ai {
                        self.toggle_agent(window, cx);
                    }
                    // A waiting question being changed is put back: this is a
                    // message of its own.
                    self.settle_change(cx);
                    // What's in the composer, and a dictation there, stay.
                    let kept = self.take_agent_text(cx);
                    let dictations = std::mem::take(&mut self.dictations);
                    self.set_agent_text(&t, cx);
                    self.send_agent_message(window, cx);
                    self.dictations = dictations;
                    if !kept.trim().is_empty() {
                        let unsent = self.agent_text(cx);
                        self.set_agent_text(format!("{kept} {unsent}").trim_end(), cx);
                    }
                }
                Target::Note => {
                    self.editor.update(cx, |ed, _| {
                        // Selected since: the words don't replace it.
                        if ed.core.sel != place.1
                            && let Some(sel) = &mut ed.core.sel
                        {
                            sel.anchor = sel.caret;
                        }
                    });
                    if !self.editor.update(cx, |ed, cx| ed.insert_dictated(&t, cx)) {
                        self.editor.update(cx, |ed, cx| ed.show_notice("Put the cursor in the note where the words should go.".into(), cx));
                    }
                }
            },
        }
    }
}

/// What the pill says, while a mic is on: None when none is. The AI
/// panel's own microphone has none: its words go in the panel's field, so
/// that says it, not a sign over the note (`Workspace::field_says`; the
/// owner, 2026-12-30).
pub(crate) fn pill_label(ws: &Workspace, _cx: &gpui::App) -> Option<String> {
    let what = if ws.ptt.on {
        match ws.ptt.target {
            Target::Note => "Dictating\u{2026}",
            Target::Ai => "Listening for the assistant\u{2026}",
        }
    } else if ws.quiz_ear.on {
        "Listening for your answer\u{2026}"
    } else {
        return None;
    };
    // What's been heard, its last 60 characters.
    let heard = ws.ptt.text.trim();
    let tail: String = {
        let n = heard.chars().count();
        heard.chars().skip(n.saturating_sub(60)).collect()
    };
    Some(if tail.is_empty() { what.to_string() } else { format!("{what} {tail}") })
}

/// The pill shown while a mic is on (push-to-talk, the quiz): near the caret, or at the window's foot.
pub(crate) fn pill(ws: &Workspace, cx: &mut gpui::Context<Workspace>) -> Option<gpui::AnyElement> {
    use crate::design::color;
    use gpui::*;
    let label = pill_label(ws, cx)?;
    // The toasts' ground; its own round shape and size stay, a live mark.
    let body = crate::design::toast_ground(div().id("mic-pill"))
        .debug_selector(|| "mic-pill".into())
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(4.))
        .max_w(px(420.))
        .rounded(px(999.))
        .text_size(px(crate::design::shape::ui_small()))
        .text_color(color::foreground())
        .child(div().size(px(8.)).rounded(px(4.)).bg(color::destructive()))
        .child(label);
    // Near the caret when there is one; else at the window's foot.
    let el = match ws.editor.read(cx).caret_bounds() {
        Some(at) => deferred(anchored().position(point(at.origin.x, at.origin.y + at.size.height + px(6.))).snap_to_window_with_margin(px(8.)).child(body))
            .with_priority(2)
            .into_any_element(),
        None => div().absolute().bottom(px(24.)).left_0().right_0().flex().justify_center().child(body).into_any_element(),
    };
    Some(el)
}

#[cfg(test)]
#[path = "voice_commands_tests.rs"]
mod tests;
