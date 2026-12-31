//! Every mic starts here (ai-control-voice.md, step 5): the composer's,
//! Live, the quiz and push-to-talk, in the language from Settings ›
//! Privacy (`settings::speech_locale`), and a failure said in plain words
//! (`failed`).

use crate::settings::SpeechEngine;
use learning_skills_speech::{Recognizer, SpeechError, Transcript, WhisperState};

/// Why the mic didn't start: in plain words, and the details "Copy
/// details" copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicError {
    pub plain: String,
    pub details: String,
}

impl crate::app::Workspace {
    /// Start listening, in the language from Settings; on the older
    /// recognizer, Apple's newer model may be offered (`speech_model`).
    /// With Whisper chosen, Apple's isn't used, nor offered; without
    /// Whisper's files, it stands in.
    pub(crate) fn listen(&mut self, cx: &mut gpui::Context<Self>) -> Result<(Recognizer, async_channel::Receiver<Transcript>), MicError> {
        // One at a time: the composer's stays on until it's stopped.
        self.composer_mics_off(cx);
        self.pause_clips(cx);
        crate::video_window::hush(cx);
        let locale = crate::settings::speech_locale();
        let engine = crate::settings::speech_engine();
        if engine == SpeechEngine::Whisper {
            match crate::settings::whisper_state() {
                WhisperState::Ready => TOLD.with(|t| t.set(false)),
                gone => return self.listen_without_whisper(gone, &locale, cx),
            }
        }
        let started = start(engine, &locale, crate::settings::dictation_on_device());
        if engine == SpeechEngine::Mac {
            let analyzer = started.as_ref().is_ok_and(|(rec, _)| rec.is_analyzer());
            self.offer_speech_model(locale.clone(), analyzer, cx);
        }
        started.map_err(|e| failed(&e, &locale))
    }

    /// Whisper is chosen, but its files are `gone`: the Mac's recognition
    /// listens, which is said once. Whoever chose Whisper may have done so
    /// to keep what they say on this Mac: it stays here, whatever
    /// "Dictation on this Mac only" says.
    fn listen_without_whisper(&mut self, gone: WhisperState, locale: &str, cx: &mut gpui::Context<Self>) -> Result<(Recognizer, async_channel::Receiver<Transcript>), MicError> {
        let started = start(SpeechEngine::Mac, locale, true);
        // Apple's newer one is used once it's known that its model is here:
        // asked now, for the next time. (It isn't offered: Whisper is chosen.)
        #[cfg(not(test))]
        drop(learning_skills_speech::refresh_model_status(locale));
        let what = if gone == WhisperState::Missing { "Whisper\u{2019}s files aren\u{2019}t on this Mac" } else { "One of Whisper\u{2019}s files can\u{2019}t be used" };
        const WHERE: &str = "Settings \u{203A} AI \u{203A} More AI settings";
        if let Err(e @ (SpeechError::NotOnDevice(_) | SpeechError::UnsupportedLanguage(_))) = &started {
            let language = crate::settings::language_name(locale);
            let plain = format!("{what}, and the Mac can\u{2019}t recognise {language} by itself. See \u{201C}Speech recognition\u{201D} in {WHERE}.");
            if !self.agent_open {
                // (The callers say it in the panel.)
                self.editor.update(cx, |ed, cx| ed.show_notice(plain.clone(), cx));
            }
            return Err(MicError { plain, details: format!("{e:?}") });
        }
        if started.is_ok() && !TOLD.with(|t| t.replace(true)) {
            let told = format!("{what}, so the Mac\u{2019}s speech recognition is used for now. See {WHERE}.");
            self.editor.update(cx, |ed, cx| ed.show_notice(told, cx));
        }
        started.map_err(|e| failed(&e, locale))
    }
}

thread_local! {
    /// It was said that the Mac's recognition stands in for Whisper: once,
    /// until Whisper's files were there again.
    static TOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn start(engine: SpeechEngine, locale: &str, on_device: bool) -> Result<(Recognizer, async_channel::Receiver<Transcript>), SpeechError> {
    #[cfg(test)]
    {
        LAST_LOCALE.with(|l| *l.borrow_mut() = Some(locale.to_string()));
        LAST_ENGINE.with(|l| l.set(Some(engine)));
        LAST_ON_DEVICE.with(|l| l.set(Some(on_device)));
        if STARTS.with(|s| s.get()) {
            return Ok((Recognizer::idle_for_test(), async_channel::unbounded().1));
        }
        Err(FAILS_WITH.with(|f| f.borrow().clone()).unwrap_or(SpeechError::Unsupported))
    }
    #[cfg(not(test))]
    match engine {
        SpeechEngine::Mac => Recognizer::start(locale, on_device),
        SpeechEngine::Whisper => Recognizer::start_whisper(locale, &crate::settings::whisper_folder()),
    }
}

/// The plain words for `e`, the language being `locale`.
pub fn failed(e: &SpeechError, locale: &str) -> MicError {
    let name = |tag: &str| crate::settings::language_name(if tag.is_empty() { locale } else { tag });
    let plain = match e {
        SpeechError::UnsupportedLanguage(tag) => {
            format!("Speech in {} can\u{2019}t be recognised on this Mac. Choose another language in Settings \u{203A} AI \u{203A} More AI settings.", name(tag))
        }
        SpeechError::NotOnDevice(tag) => format!(
            "This Mac can\u{2019}t recognise {} by itself. Turn off \u{201C}Dictation on this Mac only\u{201D} in Settings \u{203A} Privacy, or choose another language.",
            name(tag)
        ),
        SpeechError::NoModel => "Whisper\u{2019}s model isn\u{2019}t on this Mac. Choose the Mac\u{2019}s speech recognition in Settings \u{203A} AI \u{203A} More AI settings.".into(),
        _ => crate::app::MIC_FAILED.into(),
    };
    MicError { plain, details: format!("{e:?}") }
}

#[cfg(test)]
thread_local! {
    /// Tests: the language the last mic asked for.
    pub static LAST_LOCALE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// And the recognizer.
    pub static LAST_ENGINE: std::cell::Cell<Option<SpeechEngine>> = const { std::cell::Cell::new(None) };
    /// Whether it was to stay on this Mac.
    static LAST_ON_DEVICE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// The next ones start (and hear nothing).
    static STARTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Why the next ones don't start (`Unsupported` when not said).
    static FAILS_WITH: std::cell::RefCell<Option<SpeechError>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
#[path = "mic_tests.rs"]
pub(crate) mod tests;
