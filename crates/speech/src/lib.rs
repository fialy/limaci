//! Dictation via `SFSpeechRecognizer`, or Whisper (`whisper`). macOS-only. Non-macOS targets get
//! `SpeechError::Unsupported` from every entry point.
//!
//! The macOS backend wires `AVAudioEngine` (input tap) to
//! `SFSpeechAudioBufferRecognitionRequest`, which feeds
//! `SFSpeechRecognizer::recognitionTaskWithRequest:resultHandler:`. Partial
//! + final transcripts are forwarded through an `async_channel` so the UI
//! can `recv().await` them from a GPUI foreground task.
//!
//! Requires the host binary to run as a `.app` bundle with
//! `NSMicrophoneUsageDescription` and `NSSpeechRecognitionUsageDescription`
//! in Info.plist; otherwise macOS denies microphone capture silently and
//! `SFSpeechRecognizer::requestAuthorization` will crash.

use async_channel::Receiver;

/// The mic's last loudness, shared with the audio tap: an `f32` in dB,
/// NaN before any.
#[derive(Clone, Debug)]
pub(crate) struct Level(std::sync::Arc<std::sync::atomic::AtomicU32>);

impl Default for Level {
    fn default() -> Self {
        Level(std::sync::Arc::new(std::sync::atomic::AtomicU32::new(f32::NAN.to_bits())))
    }
}

impl Level {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn set(&self, db: f32) {
        self.0.store(db.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> Option<f32> {
        let db = f32::from_bits(self.0.load(std::sync::atomic::Ordering::Relaxed));
        (!db.is_nan()).then_some(db)
    }
}

/// The loudness of `samples` (−1…1) in dB: their RMS; −140 for silence.
pub fn rms_db(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return -140.0;
    }
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (10.0 * mean.max(1e-14).log10()).max(-140.0)
}

/// Authorization state matching `SFSpeechRecognizerAuthorizationStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStatus {
    NotDetermined,
    Denied,
    Restricted,
    Authorized,
    Unsupported,
}

/// One frame of recognition output. `is_final` marks the last update of a
/// given utterance — before that, `text` is a running partial transcript.
#[derive(Debug, Clone)]
pub struct Transcript {
    pub text: String,
    pub is_final: bool,
}

/// How the text of a recognizer's error ends when macOS refuses to
/// listen because Dictation and Siri are both off, as on a new account.
const DICTATION_OFF: &str = " [kLSRErrorDomain 201])";

/// A recognizer's error as a transcript's text. `message` is in the Mac's
/// language, so the error's domain and code are in it too. That nothing was
/// said keeps its one fixed text.
#[cfg(any(target_os = "macos", test))]
fn error_text(domain: &str, code: isize, message: &str) -> String {
    const SILENCE: &str = "No speech detected";
    if message == SILENCE || (domain == "kAFAssistantErrorDomain" && code == 1110) {
        return format!("(recognition error: {SILENCE})");
    }
    format!("(recognition error: {message} [{domain} {code}])")
}

/// `text` is the error of a Mac with Dictation off (`error_text`).
pub fn is_dictation_off(text: &str) -> bool {
    text.starts_with("(recognition error: ") && text.ends_with(DICTATION_OFF)
}

#[cfg(test)]
mod error_text_tests {
    use super::{error_text, is_dictation_off};

    /// Known by its code, whatever the Mac's language.
    #[test]
    fn dictation_off_is_known_by_its_code() {
        for message in ["Siri and Dictation are disabled", "Siri en Dicteren zijn uitgeschakeld", ""] {
            assert!(is_dictation_off(&error_text("kLSRErrorDomain", 201, message)), "{message}");
        }
        for (domain, code) in [("kLSRErrorDomain", 102), ("kLSRErrorDomain", 1201), ("kAFAssistantErrorDomain", 201)] {
            assert!(!is_dictation_off(&error_text(domain, code, "Siri and Dictation are disabled")), "{domain} {code}");
        }
        assert!(!is_dictation_off("what does [kLSRErrorDomain 201])"), "words said aren't an error");
    }

    #[test]
    fn an_error_keeps_its_message_and_code_and_a_silence_its_text() {
        assert_eq!(error_text("kLSRErrorDomain", 102, "No asset"), "(recognition error: No asset [kLSRErrorDomain 102])");
        for message in ["No speech detected", "Geen spraak"] {
            assert_eq!(error_text("kAFAssistantErrorDomain", 1110, message), "(recognition error: No speech detected)");
        }
    }
}

#[derive(Debug, Clone)]
pub enum SpeechError {
    Unsupported,
    NotAuthorized,
    /// No recognizer for this language (its tag).
    UnsupportedLanguage(String),
    /// This language can't be recognised on the device alone (its tag).
    NotOnDevice(String),
    /// Whisper's model isn't in its folder (`whisper_state`).
    NoModel,
    Backend(String),
}

/// The languages the recognizer has, as tags ("en-US"); empty when
/// that's unknown (off macOS).
pub fn supported_locales() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        mac::supported_locales()
    }
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

/// This Mac's language and region, as macOS writes it ("nl_NL",
/// "en_NL@rg=nlzzzz"); None elsewhere.
pub fn system_locale() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        Some(objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string())
    }
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(all(target_os = "macos", lsk_analyzer))]
mod analyzer;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod mic;
#[cfg(target_os = "macos")]
mod whisper;

mod whisper_files;
pub use whisper_files::{WHISPER_DETECTOR, WHISPER_MODELS, WhisperFile, WhisperState};

/// Whether Whisper's model and its voice detector are in `folder`, by a
/// quick look at each.
pub fn whisper_state(folder: &std::path::Path) -> WhisperState {
    whisper_files::state(folder)
}

/// The names of what's in `folder` and isn't one of Whisper's files.
pub fn whisper_others(folder: &std::path::Path) -> Vec<String> {
    whisper_files::others(folder)
}

/// A word of a recording, as Whisper wrote it (`transcribe`).
#[derive(Clone, Debug, PartialEq)]
pub struct HeardWord {
    /// With the comma or stop after it.
    pub text: String,
    /// No space before it: a language written without them.
    pub glued: bool,
    /// Where it's said, in seconds.
    pub start: f32,
    pub end: f32,
    /// How sure Whisper was of its least sure part, 0 to 1.
    pub sure: f32,
}

/// The words of the recording at `path`, in the language `locale`, with
/// Whisper on this Mac, its files in `folder`: as they were said, with
/// nothing tidied. `progress` is told how much is done (0 to 1). `None`:
/// `stop` was set meanwhile. Slow: never on the main thread.
pub fn transcribe(path: &std::path::Path, locale: &str, folder: &std::path::Path, stop: &std::sync::atomic::AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<Option<Vec<HeardWord>>, SpeechError> {
    #[cfg(target_os = "macos")]
    return whisper::transcribe(path, locale, folder, stop, progress);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, locale, folder, stop, progress);
        Err(SpeechError::Unsupported)
    }
}

/// Whether this build has SpeechAnalyzer (macOS 26+, `swift/`); without
/// it (swiftc missing or failed at build time), SFSpeechRecognizer only.
pub const HAS_ANALYZER: bool = cfg!(all(target_os = "macos", lsk_analyzer));

/// The state of a language's on-device SpeechAnalyzer model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelStatus {
    /// Not in this build, older macOS, or no model for the language.
    Unavailable,
    /// Apple has one; it isn't on this Mac.
    NotInstalled,
    Downloading,
    Installed,
}

/// A model download's news; `Done`, `Failed` and `Cancelled` end it.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadEvent {
    /// 0.0 to 1.0.
    Progress(f64),
    Done,
    Failed(String),
    Cancelled,
}

/// What's known of each language's model (`refresh_model_status`).
static KNOWN: std::sync::Mutex<std::collections::BTreeMap<String, ModelStatus>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn known(locale: &str, s: ModelStatus) {
    if let Ok(mut k) = KNOWN.lock() {
        k.insert(locale.to_string(), s);
    }
}

/// The model's state as last found (None: not asked yet). Never waits.
pub fn model_status(locale: &str) -> Option<ModelStatus> {
    if !HAS_ANALYZER {
        return Some(ModelStatus::Unavailable);
    }
    KNOWN.lock().ok()?.get(locale).copied()
}

/// Ask again; the answer comes once on the channel, and `model_status`
/// knows it from then.
pub fn refresh_model_status(locale: &str) -> Receiver<ModelStatus> {
    let (tx, rx) = async_channel::bounded(1);
    #[cfg(all(target_os = "macos", lsk_analyzer))]
    {
        let (itx, irx) = async_channel::bounded(1);
        let tag = locale.to_string();
        std::thread::spawn(move || {
            if let Ok(s) = irx.recv_blocking() {
                known(&tag, s);
                let _ = tx.try_send(s);
            }
        });
        analyzer::status(locale, itx);
    }
    #[cfg(not(all(target_os = "macos", lsk_analyzer)))]
    {
        known(locale, ModelStatus::Unavailable);
        let _ = tx.try_send(ModelStatus::Unavailable);
    }
    rx
}

/// Downloading a language's model: only when the person asked for it.
pub struct ModelDownload {
    #[cfg(all(target_os = "macos", lsk_analyzer))]
    inner: analyzer::Download,
}

impl ModelDownload {
    pub fn start(locale: &str) -> Result<(Self, Receiver<DownloadEvent>), SpeechError> {
        #[cfg(all(target_os = "macos", lsk_analyzer))]
        {
            let (itx, irx) = async_channel::unbounded();
            let (tx, rx) = async_channel::unbounded();
            let inner = analyzer::Download::start(locale, itx).ok_or(SpeechError::Unsupported)?;
            let tag = locale.to_string();
            std::thread::spawn(move || {
                while let Ok(e) = irx.recv_blocking() {
                    let end = !matches!(e, DownloadEvent::Progress(_));
                    if e == DownloadEvent::Done {
                        known(&tag, ModelStatus::Installed);
                    }
                    let _ = tx.send_blocking(e);
                    if end {
                        break;
                    }
                }
            });
            Ok((Self { inner }, rx))
        }
        #[cfg(not(all(target_os = "macos", lsk_analyzer)))]
        {
            let _ = locale;
            Err(SpeechError::Unsupported)
        }
    }

    pub fn cancel(&self) {
        #[cfg(all(target_os = "macos", lsk_analyzer))]
        self.inner.cancel();
    }
}
#[cfg(target_os = "macos")]
mod speak_mac;

/// Request microphone + speech-recognition authorization. The callback
/// resolves on an Apple-chosen thread; keep its body short.
#[cfg(target_os = "macos")]
pub fn request_authorization<F: FnOnce(AuthStatus) + Send + 'static>(cb: F) {
    mac::request_authorization(cb);
}

#[cfg(not(target_os = "macos"))]
pub fn request_authorization<F: FnOnce(AuthStatus) + Send + 'static>(cb: F) {
    std::thread::spawn(move || cb(AuthStatus::Unsupported));
}

/// A live dictation session. Drop to stop; or call `stop()` explicitly.
pub struct Recognizer {
    #[cfg(target_os = "macos")]
    backend: Option<mac::Backend>,
    /// SpeechAnalyzer, when the language's model is installed.
    #[cfg(all(target_os = "macos", lsk_analyzer))]
    analyzer: Option<analyzer::Session>,
    /// Whisper, when it was asked for (`start_whisper`).
    #[cfg(target_os = "macos")]
    whisper: Option<whisper::Session>,
    /// `stop()` has ended the audio.
    ended: std::cell::Cell<bool>,
    /// The mic level, SFSpeechRecognizer's or Whisper's (the analyzer keeps its own).
    level: Level,
    /// Tests: how many times the audio was ended.
    #[cfg(test)]
    ended_for_test: std::cell::Cell<u32>,
}

impl Recognizer {
    /// Start a recognition session for the given BCP-47 locale (e.g.
    /// `"en-US"`). The returned receiver streams `Transcript`s;
    /// `is_final == true` marks the last frame. `on_device`: recognised on
    /// this Mac only, never sent to Apple.
    #[cfg(target_os = "macos")]
    pub fn start(locale: &str, on_device: bool) -> Result<(Self, Receiver<Transcript>), SpeechError> {
        let (tx, rx) = async_channel::unbounded::<Transcript>();
        // SpeechAnalyzer (always on this Mac) once its model is here and
        // speech is allowed; else SFSpeechRecognizer, as before.
        #[cfg(lsk_analyzer)]
        if model_status(locale) == Some(ModelStatus::Installed)
            && mac::speech_allowed()
            && let Some(s) = analyzer::Session::start(locale, tx.clone())
        {
            return Ok((Self { backend: None, analyzer: Some(s), whisper: None, ended: Default::default(), level: Level::default(), #[cfg(test)] ended_for_test: Default::default() }, rx));
        }
        let level = Level::default();
        let backend = mac::Backend::start(locale, on_device, tx, level.clone())?;
        Ok((
            Self {
                backend: Some(backend),
                #[cfg(lsk_analyzer)]
                analyzer: None,
                whisper: None,
                ended: Default::default(),
                level,
                #[cfg(test)]
                ended_for_test: Default::default(),
            },
            rx,
        ))
    }

    /// Start listening with Whisper, its files in `folder`: always on this
    /// Mac. The same `Transcript`s come, each partial the whole text so
    /// far, about once a second; earlier words may still change in it.
    #[cfg(target_os = "macos")]
    pub fn start_whisper(locale: &str, folder: &std::path::Path) -> Result<(Self, Receiver<Transcript>), SpeechError> {
        let (tx, rx) = async_channel::unbounded::<Transcript>();
        let level = Level::default();
        let session = whisper::Session::start(locale, folder, tx, level.clone())?;
        Ok((
            Self {
                backend: None,
                #[cfg(lsk_analyzer)]
                analyzer: None,
                whisper: Some(session),
                ended: Default::default(),
                level,
                #[cfg(test)]
                ended_for_test: Default::default(),
            },
            rx,
        ))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start_whisper(_locale: &str, _folder: &std::path::Path) -> Result<(Self, Receiver<Transcript>), SpeechError> {
        Err(SpeechError::Unsupported)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start(_locale: &str, _on_device: bool) -> Result<(Self, Receiver<Transcript>), SpeechError> {
        Err(SpeechError::Unsupported)
    }

    /// A session with no backend, counting its ends (tests, also the
    /// app's: it hears nothing and opens no microphone).
    #[cfg(any(test, feature = "idle"))]
    pub fn idle_for_test() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            backend: None,
            #[cfg(all(target_os = "macos", lsk_analyzer))]
            analyzer: None,
            #[cfg(target_os = "macos")]
            whisper: None,
            ended: Default::default(),
            level: Level::default(),
            #[cfg(test)]
            ended_for_test: Default::default(),
        }
    }

    /// Stop listening: the audio ends now, and the last words, then the
    /// final text, still come. Idempotent; safe to call from mouse-up and
    /// pointer-leave.
    pub fn stop(&self) {
        if self.ended.replace(true) {
            return;
        }
        #[cfg(test)]
        self.ended_for_test.set(self.ended_for_test.get() + 1);
        #[cfg(target_os = "macos")]
        if let Some(b) = &self.backend {
            b.end_audio();
        }
        #[cfg(all(target_os = "macos", lsk_analyzer))]
        if let Some(a) = &self.analyzer {
            a.stop();
        }
        #[cfg(target_os = "macos")]
        if let Some(w) = &self.whisper {
            w.stop();
        }
    }

    /// The mic's loudness now, in dB (its last ~0.1 s); `None` when it
    /// isn't known (before any audio, or after the audio ended).
    pub fn level(&self) -> Option<f32> {
        if self.ended.get() {
            return None;
        }
        #[cfg(all(target_os = "macos", lsk_analyzer))]
        if let Some(a) = &self.analyzer {
            return a.level();
        }
        self.level.get()
    }

    /// Whether this session is SpeechAnalyzer's.
    pub fn is_analyzer(&self) -> bool {
        #[cfg(all(target_os = "macos", lsk_analyzer))]
        return self.analyzer.is_some();
        #[cfg(not(all(target_os = "macos", lsk_analyzer)))]
        false
    }

    /// Whether this session is Whisper's.
    pub fn is_whisper(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.whisper.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        self.stop();
        #[cfg(target_os = "macos")]
        if let Some(b) = self.backend.take() {
            b.shutdown();
        }
    }
}

// ---------- audio recording ----------

/// Record microphone input to an AAC `.m4a` file. Thin wrapper around
/// `AVAudioRecorder`; drop or `stop()` to finish and finalize the file.
pub struct Recorder {
    #[cfg(target_os = "macos")]
    backend: Option<mac::RecorderBackend>,
}

impl Recorder {
    /// Begin recording to `path`. Returns immediately; the file is written
    /// as audio arrives and finalized when `stop()` is called (or Drop runs).
    #[cfg(target_os = "macos")]
    pub fn start(path: &std::path::Path) -> Result<Self, SpeechError> {
        let backend = mac::RecorderBackend::start(path)?;
        Ok(Self { backend: Some(backend) })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start(_path: &std::path::Path) -> Result<Self, SpeechError> {
        Err(SpeechError::Unsupported)
    }

    /// How long it has recorded, in seconds.
    pub fn time(&self) -> f32 {
        #[cfg(target_os = "macos")]
        if let Some(b) = &self.backend {
            return b.time();
        }
        0.
    }

    /// How loud the microphone is now, in dB (0 the loudest).
    pub fn level(&self) -> Option<f32> {
        #[cfg(target_os = "macos")]
        if let Some(b) = &self.backend {
            return Some(b.level());
        }
        None
    }

    /// Stop recording and return the clip's duration in seconds.
    #[cfg(target_os = "macos")]
    pub fn stop(mut self) -> f32 {
        self.backend
            .take()
            .map(|b| b.stop())
            .unwrap_or(0.0)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn stop(self) -> f32 {
        0.0
    }
}

/// Play back a recorded clip. Dropping or calling `stop()` halts playback.
pub struct Player {
    #[cfg(target_os = "macos")]
    backend: Option<mac::PlayerBackend>,
}

impl Player {
    /// Play the clip at `path` from `at` seconds.
    #[cfg(target_os = "macos")]
    pub fn play(path: &std::path::Path, at: f32) -> Result<Self, SpeechError> {
        Self::play_at(path, at, 1.)
    }

    /// `play`, at `rate` times the speed it was said (0.5 to 2), the voice
    /// as high as it was.
    #[cfg(target_os = "macos")]
    pub fn play_at(path: &std::path::Path, at: f32, rate: f32) -> Result<Self, SpeechError> {
        let backend = mac::PlayerBackend::play(path, at, rate)?;
        Ok(Self { backend: Some(backend) })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn play_at(_path: &std::path::Path, _at: f32, _rate: f32) -> Result<Self, SpeechError> {
        Err(SpeechError::Unsupported)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn play(_path: &std::path::Path, _at: f32) -> Result<Self, SpeechError> {
        Err(SpeechError::Unsupported)
    }

    /// Where it is, in seconds; 0 when it has ended.
    pub fn time(&self) -> f32 {
        #[cfg(target_os = "macos")]
        if let Some(b) = &self.backend {
            return b.time();
        }
        0.
    }

    /// Go on from `at` seconds.
    pub fn seek(&self, at: f32) {
        #[cfg(target_os = "macos")]
        if let Some(b) = &self.backend {
            b.seek(at);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = at;
    }

    /// Whether it still plays: false once it has ended.
    pub fn playing(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(b) = &self.backend {
            return b.playing();
        }
        false
    }

    pub fn stop(mut self) {
        #[cfg(target_os = "macos")]
        if let Some(b) = self.backend.take() {
            b.stop();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(b) = self.backend.take() {
            b.stop();
        }
    }
}

/// How long a clip is, in seconds; `None` when it can't be played (cut off
/// before it was finished, say). Nothing is played.
pub fn clip_length(path: &std::path::Path) -> Option<f32> {
    #[cfg(target_os = "macos")]
    return mac::clip_length(path);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

/// How loud a clip is along its length: `n` peaks, each 0 to 1. `None`
/// when it can't be read. Reads the whole file: not on the main thread.
pub fn peaks(path: &std::path::Path, n: usize) -> Option<Vec<f32>> {
    #[cfg(target_os = "macos")]
    return mac::peaks(path, n);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, n);
        None
    }
}

// ---------- speaking ----------

/// Speaks text aloud with Apple's system voices, on this Mac, with no
/// network. Sentences are queued and said in turn; `stop` ends it at once.
/// Use it from the main thread.
pub struct Speaker {
    #[cfg(target_os = "macos")]
    backend: speak_mac::SpeakerBackend,
}

impl Speaker {
    #[cfg(target_os = "macos")]
    pub fn new() -> Result<Self, SpeechError> {
        Ok(Self { backend: speak_mac::SpeakerBackend::new() })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn new() -> Result<Self, SpeechError> {
        Err(SpeechError::Unsupported)
    }

    /// Queue `text`, in a voice for `language` (a BCP-47 tag such as
    /// "nl" or "en-GB") when one is installed, else the system's voice.
    pub fn speak(&self, text: &str, language: Option<&str>) {
        #[cfg(target_os = "macos")]
        self.backend.speak(text, language);
        #[cfg(not(target_os = "macos"))]
        let _ = (text, language);
    }

    /// Stop now, and drop whatever was queued.
    pub fn stop(&self) {
        #[cfg(target_os = "macos")]
        self.backend.stop();
    }

    pub fn is_speaking(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.backend.is_speaking();
        #[cfg(not(target_os = "macos"))]
        false
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Whether a voice is installed for `language` ("nl", "en-GB").
pub fn has_voice(language: &str) -> bool {
    #[cfg(target_os = "macos")]
    return speak_mac::has_voice(language);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = language;
        false
    }
}

/// The language `text` is mostly in, as a BCP-47 tag ("en", "nl"), if it
/// can be told.
pub fn language_of(text: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    return speak_mac::language_of(text);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = text;
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod speak_tests {
    use super::*;

    #[test]
    fn the_language_of_a_text() {
        assert_eq!(language_of("This is a sentence in English, about trees and roots.").as_deref(), Some("en"));
        assert_eq!(language_of("Dit is een zin in het Nederlands, over bomen en wortels.").as_deref(), Some("nl"));
        assert_eq!(language_of(""), None);
    }

    /// Every Mac has English voices; a made-up language has none.
    #[test]
    fn voices_for_a_language() {
        assert!(has_voice("en"));
        assert!(has_voice("en-US"));
        assert!(!has_voice("xx"));
    }

    /// `stop()` ends the audio at once, so the recognizer's final text
    /// comes now (push-to-talk), not when the session is dropped.
    #[test]
    fn stop_ends_the_audio_at_once_and_only_once() {
        let rec = Recognizer::idle_for_test();
        assert_eq!(rec.ended_for_test.get(), 0);
        rec.stop();
        assert_eq!(rec.ended_for_test.get(), 1, "stop ends the audio");
        rec.stop();
        assert_eq!(rec.ended_for_test.get(), 1, "once");
    }

    /// scripts/test-speech-fallback.sh builds this crate with swiftc,
    /// without it, and with one that fails, and says which to expect.
    #[test]
    fn built_with_speech_analyzer_unless_swiftc_is_missing_or_fails() {
        match option_env!("LSK_EXPECT_ANALYZER") {
            Some("1") => assert!(HAS_ANALYZER, "swiftc is there: the shim is built"),
            Some("0") => {
                assert!(!HAS_ANALYZER, "no shim");
                // And all still answers, as SFSpeechRecognizer's.
                assert_eq!(model_status("nl-NL"), Some(ModelStatus::Unavailable));
                assert_eq!(refresh_model_status("nl-NL").recv_blocking(), Ok(ModelStatus::Unavailable));
                assert!(ModelDownload::start("nl-NL").is_err());
            }
            _ => {}
        }
    }

    /// SpeechAnalyzer's models on this Mac: asked, never downloaded.
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "asks macOS"]
    fn this_macs_speech_models() {
        for tag in ["en-US", "en-GB", "nl-NL", "xx-XX"] {
            let s = refresh_model_status(tag).recv_blocking().unwrap();
            println!("{tag}: {s:?}");
            assert_eq!(model_status(tag), Some(s));
        }
    }

    /// The recognizer's languages on this Mac, as tags, and this Mac's own.
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "asks macOS"]
    fn this_macs_languages() {
        let list = supported_locales();
        println!("system {:?}; {} supported: {list:?}", system_locale(), list.len());
        assert!(list.iter().any(|t| t == "en-US"), "{list:?}");
        assert!(list.iter().all(|t| !t.contains('_')));
    }

    /// Real speech, out loud: run by hand (`cargo test -p
    /// learning_skills_speech -- --ignored`). Each sentence is heard,
    /// and the speaker says when it's done.
    #[test]
    #[ignore = "speaks out loud"]
    fn speaks_out_loud_in_two_languages() {
        let s = Speaker::new().unwrap();
        for (text, lang) in [("Voice check: one sentence in English.", "en"), ("Spraaktest: een zin in het Nederlands.", "nl")] {
            s.speak(text, Some(lang));
            let t = std::time::Instant::now();
            let mut started = false;
            while t.elapsed() < std::time::Duration::from_secs(15) {
                started |= s.is_speaking();
                if started && !s.is_speaking() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(started, "{lang}: never started");
            assert!(!s.is_speaking(), "{lang}: still speaking after 15 s");
            eprintln!("{lang}: spoke for {:?}", t.elapsed());
        }
    }

    /// Speaking and stopping, without sound: stopped at once, so nothing
    /// is heard while the tests run.
    #[test]
    fn speak_then_stop() {
        let s = Speaker::new().unwrap();
        s.speak("test", Some("en"));
        s.stop();
        drop(s);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod clip_tests {
    /// Half a second of silence, as a WAV file; then a file that isn't one.
    #[test]
    fn a_clips_length_and_none_for_what_cant_be_played() {
        let path = std::env::temp_dir().join(format!("lskills-clip-{}.wav", std::process::id()));
        let (rate, data) = (8000u32, vec![0u8; 8000]);
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + data.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend((data.len() as u32).to_le_bytes());
        wav.extend(&data);
        std::fs::write(&path, &wav).unwrap();
        let s = super::clip_length(&path);
        assert!(s.is_some_and(|s| (s - 0.5).abs() < 0.01), "{s:?}");
        let p = super::peaks(&path, 10).expect("peaks");
        assert_eq!(p.len(), 10);
        assert!(p.iter().all(|p| (0. ..=1.).contains(p)), "{p:?}");
        std::fs::write(&path, b"half a recording").unwrap();
        assert_eq!(super::clip_length(&path), None);
        assert_eq!(super::peaks(&path, 10), None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(super::clip_length(&path), None);
    }
}
