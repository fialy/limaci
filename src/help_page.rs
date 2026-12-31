//! Settings › Help: how to talk to the AI, the words it knows by heart, and
//! the keys used most (the owner, 2026-12-31). The words come from
//! `voice_commands::PHRASES` and each key from the keys as they are set, so
//! the page can't say something else than the app does.

use super::*;
use crate::voice_commands::{PHRASES, Target};

const TALK: &str = "Talk to the AI";
const OWN_WORDS: &str = "Or ask in your own words, spoken or typed";
const ASK: [&str; 3] = ["Open my note about rhythm", "Rename this note to Chords", "Move this note under Guitar"];
/// The fixed words are heard by push-to-talk alone (`voice_commands`).
pub(super) const ONLY_HELD: &str = "These words work only while you hold the keys, not after a click on the microphone.";
pub(super) const TO_THE_AI: &str = "Hold the keys, say one thing, and let go.";
pub(super) const TO_THE_NOTE: &str = "Hold the keys, talk, and let go. Your words go into the note, as you chose in Settings.";
/// The keys shown, by command.
const KEYS: [(&str, &str); 5] =
    [("New note", "note.new"), ("Search", "search.open"), ("Go to the AI", "focus.agent"), ("Start or stop a recording", "recording.toggle"), ("Stop the AI", "ai.stop")];

/// The words push-to-talk runs by itself, in Dutch or in English: the
/// table has them in turn, English first.
pub(super) fn words(dutch: bool) -> Vec<&'static str> {
    PHRASES.iter().skip(usize::from(dutch)).step_by(2).map(|p| p.0).collect()
}

/// Dutch is the language it listens in.
fn hears_dutch(v: &Settings) -> bool {
    crate::settings::resolve_locale(v.speech_language, learning_skills_speech::system_locale().as_deref(), &[]).starts_with("nl")
}

pub(super) fn body<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    let s = h.settings();
    let key = |id: &str, cx: &App| crate::shortcuts::key_of_command(id, None, cx);
    let held = key("voice.push_to_talk", cx);
    let talk = [
        Some(row("Have a talk", Some("Click the microphone in the AI panel and talk. Click it again to stop. If the Mac\u{2019}s own speech recognition can\u{2019}t hear you, turn on Dictation in System Settings \u{203A} Keyboard."), note(key("live.toggle", cx).unwrap_or_default())).into_any_element()),
        held.clone().map(|k| {
            let about = if s.values.ptt_target == Target::Note { TO_THE_NOTE } else { TO_THE_AI };
            row("Say one thing", Some(about), note(k)).into_any_element()
        }),
        held.map(|k| said(&format!("Hold {k} and say only these words"), Some(ONLY_HELD), "help-words", &words(hears_dutch(&s.values)))),
        Some(said(OWN_WORDS, None, "help-ask", &ASK)),
    ];
    let keys = KEYS.iter().map(|&(label, id)| key(id, cx).map(|k| row(label, None, note(k)).debug_selector(move || format!("help-key-{id}")).into_any_element()));
    let keys: Vec<_> = keys.collect();
    let welcome = h.welcome_note(cx).map(|id| {
        let arrow = crate::design::icon("chevron-right", 16., color::muted_foreground());
        pressable(div().id("help-welcome"), s, "help-welcome", window, cx, move |h, window, cx| {
            close_settings(h, window, cx);
            h.open_note(id, window, cx);
        })
        .debug_selector(|| "help-welcome".into())
        .rounded(px(crate::design::shape::radius()))
        .cursor_pointer()
        .hover(|d| d.bg(color::settings::group_hover()))
        .child(row("Open the Welcome note", None, arrow))
        .into_any_element()
    });
    let more = [Some(row_to(s, "help-shortcuts", "All shortcuts", "keys", None, Section::Shortcuts, window, cx)), welcome];
    vec![group(0, TALK, talk), group(1, "Keys", keys), group(2, "More", more)]
}

/// `label`, and under it each of `all` as words to say.
fn said(label: &str, about: Option<&str>, name: &'static str, all: &[&'static str]) -> AnyElement {
    block_found(label, &all.join("\n"), about)
        .child(
            div().debug_selector(move || name.into()).pt(px(2.)).pb(px(4.)).flex().flex_wrap().gap(px(6.)).children(all.iter().map(|w| {
                div()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(crate::design::shape::radius()))
                    .bg(color::muted())
                    .text_size(px(crate::design::shape::ui_small()))
                    .child(format!("\u{201C}{w}\u{201D}"))
            })),
        )
        .into_any_element()
}
