//! Whisper (whisper.cpp through whisper-rs), on this Mac only: the other
//! recognizer, chosen in Settings. Nothing here uses the network: the
//! model files are put in a folder the app names.
//!
//! Whisper hears a stretch of audio at once, not a stream. So while the mic
//! runs, a thread of ours hears what's been said so far again and again
//! (`run`), and each time the words so far go out as a partial; a later one
//! may change earlier words. Past `LONG` seconds of speech, what's before a
//! pause is settled, and only the rest is heard again. In a pause, and when
//! the mic stops, it's heard once more, with more care: that's the final.
//!
//! One hearing takes 1 to 2 s on an M4 Pro however short the audio is
//! (Whisper always looks at 30 s). Its shortcut for short audio
//! (`audio_ctx`) was tried and gives nonsense with this model.
//!
//! Whisper makes words up in silence, so only what Silero's voice detector
//! calls speech is given to it.

use crate::whisper_files::{files, whole};
use crate::{Level, SpeechError, Transcript, WHISPER_MODELS};
use async_channel::{Receiver, Sender};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::Duration;

mod file;
pub(crate) use file::transcribe;

/// Whisper's own sample rate.
const RATE: usize = 16_000;
/// This much new audio before it's heard again.
const STEP: usize = RATE * 6 / 10;
/// More speech than this: what's before a pause is settled.
const LONG: usize = RATE * 18;
/// More than this without a pause: settled at the quietest place (Whisper
/// hears 30 s at once).
const LONGEST: usize = RATE * 27;
/// Never settled in the first seconds, where there's little to go by.
const SETTLE_AFTER: usize = RATE * 5;
/// A silence is kept no longer than this.
const GAP: usize = RATE;
/// Between two stretches of speech given to Whisper.
const JOIN: usize = RATE / 10;
/// The model leaves memory (about 2 GB) this long after the last use.
const IDLE: Duration = Duration::from_secs(120);

/// Whisper's code for a language tag ("nl-NL": "nl"), if it knows it.
fn language(tag: &str) -> Option<String> {
    let lang = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    // Its names for Norwegian (Bokmål) and Cantonese.
    let lang = match lang.as_str() {
        "nb" => "no".to_string(),
        "zh" if tag.to_ascii_uppercase().ends_with("HK") => "yue".to_string(),
        _ => lang,
    };
    let known = !lang.is_empty() && lang.bytes().all(|b| b.is_ascii_alphabetic()) && whisper_rs::get_lang_id(&lang).is_some();
    known.then_some(lang)
}

// ---------- the audio ----------

/// The mic's samples at Whisper's rate: a windowed sinc, so what's above
/// 8 kHz doesn't fold back into the speech.
struct Resampler {
    /// Mic samples for each one of Whisper's.
    ratio: f64,
    /// Not used up yet; `at` is the next sample's place in it.
    held: Vec<f32>,
    at: f64,
}

impl Resampler {
    fn new(from: f64) -> Self {
        let ratio = from / RATE as f64;
        let half = Self::half(ratio);
        Self { ratio, held: vec![0.; half], at: half as f64 }
    }

    /// How far the window reaches to each side, in mic samples.
    fn half(ratio: f64) -> usize {
        (16. * ratio.max(1.)).ceil() as usize
    }

    fn push(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        use std::f64::consts::PI;
        self.held.extend_from_slice(samples);
        let half = Self::half(self.ratio);
        let cut = 0.95 / self.ratio.max(1.);
        while (self.at as usize) + half < self.held.len() {
            let mid = self.at as usize;
            let mut sum = 0.;
            for i in mid + 1 - half..=mid + half {
                let d = i as f64 - self.at;
                let x = PI * d * cut;
                let sinc = if x.abs() < 1e-9 { 1. } else { x.sin() / x };
                let window = 0.5 + 0.5 * (PI * d / half as f64).cos();
                sum += f64::from(self.held[i]) * sinc * window * cut;
            }
            out.push(sum as f32);
            self.at += self.ratio;
        }
        let used = (self.at as usize).saturating_sub(half).min(self.held.len());
        self.held.drain(..used);
        self.at -= used as f64;
    }
}

/// The middle of the quietest 0.2 s in `audio[from..]`.
fn quietest(audio: &[f32], from: usize) -> usize {
    let w = RATE / 5;
    (from..audio.len().saturating_sub(w))
        .step_by(w / 4)
        .min_by(|a, b| crate::rms_db(&audio[*a..a + w]).total_cmp(&crate::rms_db(&audio[*b..b + w])))
        .map_or(audio.len(), |i| i + w / 2)
}

// ---------- hearing ----------

/// What hears: Whisper, or a stand-in (tests).
trait Ears {
    /// Where there's speech in `audio`: from and to, in order.
    fn speech(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>, String>;
    /// The words in `audio`: quickly, or `None` if `stop` was set
    /// meanwhile; without a `stop`, with care and to the end.
    fn words(&mut self, audio: &[f32], stop: Option<&AtomicBool>) -> Result<Option<String>, String>;
}

/// The speech in `audio` alone, a little silence between its parts.
fn joined(audio: &[f32], speech: &[(usize, usize)]) -> Vec<f32> {
    let mut out = Vec::new();
    for &(a, b) in speech {
        if !out.is_empty() {
            out.extend(std::iter::repeat_n(0., JOIN));
        }
        out.extend_from_slice(&audio[a..b]);
    }
    out
}

/// `more` after `text`, one space between.
fn after(text: &str, more: &str) -> String {
    [text.trim(), more.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Silences in `audio` cut down to `GAP`, the one it opens with too; the
/// one it ends with may still be a pause, and stays. `speech` follows.
fn shorten(audio: &mut Vec<f32>, speech: &mut [(usize, usize)]) {
    let mut before = 0;
    for i in 0..speech.len() {
        let gap = speech[i].0 - before;
        if gap > GAP {
            // From its middle: each side keeps its half.
            let extra = gap - GAP;
            let at = if i == 0 { 0 } else { before + GAP / 2 };
            audio.drain(at..at + extra);
            for s in &mut speech[i..] {
                *s = (s.0 - extra, s.1 - extra);
            }
        }
        before = speech[i].1;
    }
}

/// Where to settle `audio`, with `limit` of speech or more in it: the
/// middle of its longest pause, with no more before it than Whisper hears
/// at once.
fn settle_at(audio: &[f32], speech: &[(usize, usize)], limit: usize) -> Option<usize> {
    let spoken: usize = speech.iter().map(|(a, b)| b - a).sum();
    if spoken < limit {
        return None;
    }
    let mut before = 0;
    let mut pause: Option<(usize, usize)> = None;
    let mut full = audio.len();
    for (i, &(a, b)) in speech.iter().enumerate() {
        if before + (b - a) > LONGEST {
            full = a + LONGEST - before;
            break;
        }
        before += b - a;
        let next = speech.get(i + 1).map_or(audio.len(), |s| s.0);
        if b >= SETTLE_AFTER && next - b >= RATE / 4 && pause.is_none_or(|(from, to)| next - b >= to - from) {
            pause = Some((b, next));
        }
    }
    match pause {
        Some((from, to)) => Some((from + to) / 2),
        None => (spoken >= LONGEST).then(|| quietest(&audio[..full], full.saturating_sub(RATE * 8))),
    }
}

/// What's been heard so far in a session.
#[derive(Default)]
struct Hearing {
    /// Not settled yet, at Whisper's rate.
    audio: Vec<f32>,
    /// The words before `audio`: they don't change any more.
    settled: String,
    /// The partial last sent.
    sent: String,
    /// How much of `audio` has been heard, and where its speech ended then.
    heard: usize,
    spoken_to: usize,
    /// `sent` was heard with care.
    careful: bool,
}

impl Hearing {
    /// Enough new audio to hear it again.
    fn due(&self) -> bool {
        self.audio.len() >= self.heard + STEP
    }

    /// The words so far, if they're others than the last time; `last`: the
    /// final text, always. `None` when `stop` was set meanwhile, too.
    fn hear(&mut self, ears: &mut dyn Ears, last: bool, stop: &AtomicBool) -> Result<Option<String>, String> {
        let mut speech = ears.speech(&self.audio)?;
        if speech.is_empty() && !last {
            // Silence so far; its end may be the start of a word.
            self.audio.drain(..self.audio.len().saturating_sub(GAP));
            (self.heard, self.spoken_to) = (self.audio.len(), 0);
            return Ok(None);
        }
        shorten(&mut self.audio, &mut speech);
        self.heard = self.audio.len();
        let limit = if last { LONGEST } else { LONG };
        let mut settled = false;
        while let Some(at) = settle_at(&self.audio, &speech, limit) {
            let part: Vec<_> = speech.iter().filter(|s| s.0 < at).map(|s| (s.0, s.1.min(at))).collect();
            let Some(words) = ears.words(&joined(&self.audio, &part), None)? else { return Ok(None) };
            self.settled = after(&self.settled, &words);
            self.audio.drain(..at);
            self.heard -= at;
            self.spoken_to = 0;
            speech = speech.iter().filter(|s| s.1 > at).map(|s| (s.0.max(at) - at, s.1 - at)).collect();
            settled = true;
        }
        let end = speech.last().map_or(0, |s| s.1);
        // Only quiet since the last time (the detector's end moves a bit).
        let quiet = !settled && end.abs_diff(self.spoken_to) < RATE / 10;
        if quiet && self.careful {
            // A long pause isn't kept: only its two ends.
            let extra = (self.audio.len() - end).saturating_sub(GAP * 2);
            if extra > 0 {
                self.audio.drain(end + GAP..end + GAP + extra);
                self.heard = self.audio.len();
            }
            return Ok(last.then(|| self.sent.clone()));
        }
        // In a pause already with care: the final is there when it ends.
        let careful = last || quiet;
        // After settling too, so the rest's words don't go away meanwhile.
        let words = if speech.is_empty() { Some(String::new()) } else { ears.words(&joined(&self.audio, &speech), (!careful).then_some(stop))? };
        let Some(words) = words else { return Ok(None) };
        (self.spoken_to, self.careful) = (end, careful);
        let text = after(&self.settled, &words);
        if text == self.sent && !last {
            return Ok(None);
        }
        self.sent = text.clone();
        Ok(Some(text))
    }
}

/// Hear `mic` (its buffers, at `rate`) until it's closed, `stop` set just
/// before; the words so far go to `tx`, then the final text. Ends early
/// when nobody listens to `tx`.
fn run(ears: &mut dyn Ears, mic: &Receiver<Vec<f32>>, rate: f64, stop: &AtomicBool, tx: &Sender<Transcript>) -> Result<(), String> {
    let mut resampler = Resampler::new(rate);
    let mut h = Hearing::default();
    while let Ok(b) = mic.recv_blocking() {
        resampler.push(&b, &mut h.audio);
        while let Ok(b) = mic.try_recv() {
            resampler.push(&b, &mut h.audio);
        }
        if tx.is_closed() {
            return Ok(());
        }
        if h.due()
            && !stop.load(SeqCst)
            && let Some(text) = h.hear(ears, false, stop)?
        {
            let _ = tx.try_send(Transcript { text, is_final: false });
        }
        if RUNNING.load(SeqCst) > 1 {
            // Another mic's turn at the model.
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    if tx.is_closed() {
        return Ok(());
    }
    let text = h.hear(ears, true, stop)?.unwrap_or_else(|| h.settled.clone());
    let _ = tx.try_send(Transcript { text, is_final: true });
    Ok(())
}

// ---------- the model ----------

struct Loaded {
    path: PathBuf,
    /// Loaded for the words' times (`file`).
    timed: bool,
    // Before the context it belongs to.
    state: whisper_rs::WhisperState,
    detector: whisper_rs::WhisperVadContext,
    _context: whisper_rs::WhisperContext,
}

/// The model in memory. Held for one hearing at a time, so two mics (Live
/// and push-to-talk) take turns.
static MODEL: Mutex<Option<Loaded>> = Mutex::new(None);
/// Sessions running, and how many there have been, for `IDLE`.
static RUNNING: AtomicU64 = AtomicU64::new(0);
static USED: AtomicU64 = AtomicU64::new(0);
/// The app is quitting: whatever is being heard stops.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// Why the model last couldn't be loaded: the next start says so, instead
/// of Live starting over and over.
static FAILED: Mutex<Option<String>> = Mutex::new(None);

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> i32;
    fn _exit(code: i32) -> !;
}

/// At exit, before whisper.cpp's own clean-up: that aborts the app (a
/// crash report at every quit) while a model is still in memory.
extern "C" fn unload_at_exit() {
    QUITTING.store(true, SeqCst);
    for _ in 0..300 {
        match MODEL.try_lock() {
            Ok(mut m) => return drop(m.take()),
            Err(TryLockError::Poisoned(m)) => return drop(m.into_inner().take()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    // Still busy after 3 s: leave without that clean-up.
    unsafe { _exit(0) }
}

impl Loaded {
    fn load(model: &Path, detector: &Path, timed: bool) -> Result<Self, String> {
        static ONCE: std::sync::Once = std::sync::Once::new();
        // Its log goes nowhere, not to the terminal.
        ONCE.call_once(whisper_rs::install_logging_hooks);
        let mut params = whisper_rs::WhisperContextParameters::default();
        // As whisper.cpp itself does by default: faster on the GPU.
        params.flash_attn(!timed);
        if timed {
            use whisper_rs::{DtwMode, DtwModelPreset, DtwParameters};
            let turbo = model.file_name().is_some_and(|n| n == WHISPER_MODELS[0].name);
            let model_preset = if turbo { DtwModelPreset::LargeV3Turbo } else { DtwModelPreset::LargeV3 };
            params.dtw_parameters(DtwParameters { mode: DtwMode::ModelPreset { model_preset }, ..Default::default() });
        }
        let context = whisper_rs::WhisperContext::new_with_params(model, params).map_err(|e| format!("{}: {e}", model.display()))?;
        let state = context.create_state().map_err(|e| e.to_string())?;
        let detector = whisper_rs::WhisperVadContext::new(&detector.to_string_lossy(), whisper_rs::WhisperVadContextParams::default()).map_err(|e| format!("{}: {e}", detector.display()))?;
        // After whisper.cpp has set itself up, so it runs before its end.
        static AT_EXIT: std::sync::Once = std::sync::Once::new();
        AT_EXIT.call_once(|| {
            unsafe { atexit(unload_at_exit) };
        });
        Ok(Self { path: model.to_path_buf(), timed, state, detector, _context: context })
    }
}

/// Whisper, hearing `lang`.
struct Whisper<'a> {
    model: &'a Path,
    detector: &'a Path,
    lang: &'a str,
    /// The words' times are wanted too.
    timed: bool,
}

impl Whisper<'_> {
    /// `f` with the model, loaded first if it isn't in memory; `None` when
    /// the app is quitting.
    fn with<T>(&self, f: impl FnOnce(&mut Loaded) -> Result<T, String>) -> Result<Option<T>, String> {
        let mut held = MODEL.lock().unwrap_or_else(|e| e.into_inner());
        if QUITTING.load(SeqCst) {
            return Ok(None);
        }
        // One loaded for the times does for the mic too: they don't take it
        // from each other while both are on.
        if held.as_ref().is_none_or(|m| m.path != self.model || (self.timed && !m.timed)) {
            *held = None;
            for file in [self.model, self.detector] {
                // (Said by the next look at them: not kept in `FAILED`.)
                if whole(file, &|| QUITTING.load(SeqCst))?.is_none() {
                    return Ok(None);
                }
            }
            *held = Some(Loaded::load(self.model, self.detector, self.timed).inspect_err(|e| {
                *FAILED.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.clone());
            })?);
        }
        held.as_mut().map(f).transpose()
    }

    /// Where there's speech in `audio`, as sure as `threshold` (0 to 1).
    fn speech_over(&mut self, audio: &[f32], threshold: f32) -> Result<Vec<(usize, usize)>, String> {
        if audio.len() < RATE / 10 {
            return Ok(Vec::new());
        }
        let mut p = whisper_rs::WhisperVadParams::new();
        // Its default (30 ms) clips a first word's start.
        p.set_speech_pad(200);
        p.set_threshold(threshold);
        let Some(found) = self.with(|m| Ok(m.detector.segments_from_samples(p, audio).map_err(|e| e.to_string())?.collect::<Vec<_>>()))? else {
            return Ok(Vec::new());
        };
        // In hundredths of a second.
        let at = |t: f32| ((t.max(0.) * (RATE / 100) as f32) as usize).min(audio.len());
        let mut out: Vec<(usize, usize)> = Vec::new();
        for s in found {
            let from = at(s.start).max(out.last().map_or(0, |l| l.1));
            if at(s.end) > from {
                out.push((from, at(s.end)));
            }
        }
        Ok(out)
    }
}

/// Asked by whisper.cpp between steps: stop now?
unsafe extern "C" fn should_stop(flag: *mut c_void) -> bool {
    // SAFETY: null, or the flag `words` borrows for the whole call.
    let stop = unsafe { (flag as *const AtomicBool).as_ref() };
    QUITTING.load(SeqCst) || stop.is_some_and(|s| s.load(SeqCst))
}

impl Ears for Whisper<'_> {
    fn speech(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>, String> {
        // The detector's own default.
        self.speech_over(audio, 0.5)
    }

    fn words(&mut self, audio: &[f32], stop: Option<&AtomicBool>) -> Result<Option<String>, String> {
        use whisper_rs::{FullParams, SamplingStrategy};
        // It refuses less than 0.1 s, and does badly under a second.
        let mut audio = audio.to_vec();
        audio.resize(audio.len().max(RATE * 11 / 10), 0.);
        let how = if stop.is_none() { SamplingStrategy::BeamSearch { beam_size: 5, patience: -1. } } else { SamplingStrategy::Greedy { best_of: 1 } };
        let mut p = FullParams::new(how);
        p.set_language(Some(self.lang));
        p.set_no_context(true);
        p.set_no_timestamps(true);
        p.set_suppress_nst(true);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        if stop.is_some() {
            // No second tries: the next time is soon.
            p.set_temperature_inc(0.);
        }
        let flag = stop.map_or(std::ptr::null(), |s| s as *const AtomicBool);
        // SAFETY: `should_stop` takes that flag or null, and `stop` outlives
        // the call. (whisper-rs's own closure version, in 0.16, reads its
        // closure through the wrong type.)
        unsafe {
            p.set_abort_callback(Some(should_stop));
            p.set_abort_callback_user_data(flag as *mut c_void);
        }
        let text = self.with(|m| {
            let done = m.state.full(p, &audio);
            if QUITTING.load(SeqCst) || stop.is_some_and(|s| s.load(SeqCst)) {
                return Ok(None);
            }
            done.map_err(|e| e.to_string())?;
            let mut text = String::new();
            for s in m.state.as_iter() {
                text = after(&text, &s.to_str_lossy().map_err(|e| e.to_string())?);
            }
            Ok(Some(text))
        })?;
        Ok(text.flatten())
    }
}

/// Hear `mic` with the model.
fn hear(model: &Path, detector: &Path, lang: &str, mic: &Receiver<Vec<f32>>, rate: f64, stop: &AtomicBool, tx: &Sender<Transcript>) -> Result<(), String> {
    used(|| {
        let mut ears = Whisper { model, detector, lang, timed: false };
        // Loaded while the first words are said.
        ears.with(|_| Ok(())).and_then(|_| run(&mut ears, mic, rate, stop, tx))
    })
}

/// `f`, which uses the model: that leaves memory `IDLE` after the last.
fn used<T>(f: impl FnOnce() -> T) -> T {
    RUNNING.fetch_add(1, SeqCst);
    let result = f();
    let mine = USED.fetch_add(1, SeqCst) + 1;
    RUNNING.fetch_sub(1, SeqCst);
    // One loaded for the times is slower for the mic, and goes at once.
    if RUNNING.load(SeqCst) == 0
        && let Ok(mut m) = MODEL.try_lock()
        && m.as_ref().is_some_and(|m| m.timed)
    {
        *m = None;
    }
    std::thread::spawn(move || {
        std::thread::sleep(IDLE);
        // Another is on, or was since: it does this after itself.
        if USED.load(SeqCst) == mine
            && RUNNING.load(SeqCst) == 0
            && let Ok(mut m) = MODEL.try_lock()
        {
            *m = None;
        }
    });
    result
}

/// A listening session: the mic, and the thread that hears it.
pub struct Session {
    mic: crate::mic::Mic,
    buffers: Sender<Vec<f32>>,
    stop: Arc<AtomicBool>,
}

impl Session {
    pub fn start(locale: &str, folder: &Path, tx: Sender<Transcript>, level: Level) -> Result<Self, SpeechError> {
        let (model, detector) = files(folder).ok_or(SpeechError::NoModel)?;
        let lang = language(locale).ok_or_else(|| SpeechError::UnsupportedLanguage(locale.to_string()))?;
        if let Some(why) = FAILED.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(SpeechError::Backend(why));
        }
        let (buffers, heard) = async_channel::unbounded::<Vec<f32>>();
        let to = buffers.clone();
        let mic = crate::mic::Mic::start(move |samples| {
            level.set(crate::rms_db(samples));
            let _ = to.try_send(samples.to_vec());
        })?;
        let rate = mic.rate;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::Builder::new()
            .name("whisper".into())
            .spawn(move || {
                if let Err(why) = hear(&model, &detector, &lang, &heard, rate, &stopped, &tx) {
                    let _ = tx.try_send(Transcript { text: format!("(recognition error: {why})"), is_final: true });
                }
            })
            .map_err(|e| SpeechError::Backend(e.to_string()))?;
        Ok(Self { mic, buffers, stop })
    }

    /// The mic stops; the final text still comes, if it's listened for.
    pub fn stop(&self) {
        self.mic.stop();
        self.stop.store(true, SeqCst);
        self.buffers.close();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
#[path = "whisper_tests.rs"]
mod tests;
