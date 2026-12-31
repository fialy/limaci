//! A saved recording, word for word: what was said, mistakes, repeats and
//! "uh"s too, with each word's place in the recording and how sure Whisper
//! was of it. Its words come out as it wrote them; nothing tidies them.
//!
//! Not `hear`, which is for a mic: here all the audio is there, only long
//! silences are left out, and the model is loaded another way, for the
//! words' times (DTW, which can't be had with flash attention).

use super::{RATE, Resampler, Whisper, files, language, quietest, should_stop, used};
use crate::{HeardWord, SpeechError};
use std::ffi::c_void;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// The most given to Whisper at once: it hears 30 s, and writes no more
/// than about 220 tokens.
const MOST: usize = RATE * 24;
/// So many tokens: it may have stopped for want of room, so the part is
/// heard again in two halves.
const FULL: usize = 200;
/// A silence is kept up to twice this: a quiet "uh" isn't always speech to
/// the voice detector.
const KEPT: usize = RATE;
/// No part ends in its first seconds, if it needn't.
const LEAST: usize = RATE * 5;
/// Longer than the silence inside a word, before its "t" or "k".
const GAP: usize = RATE / 5;
/// Shorter, it's a click, no word.
const CLICK: usize = RATE * 3 / 50;
/// Speech this quiet to the detector counts here (its default is 0.5).
const THRESHOLD: f32 = 0.3;

/// Whisper goes on in the style of what it's told came before: with
/// hesitations and mistakes there, it leaves them in.
fn messy(lang: &str) -> Option<&'static str> {
    match lang {
        "nl" => Some("Ehm, nou, eh, ik ik weet het niet. Zij heb, nee, zij hebt een groot tuin, eh, en de paard is bruin."),
        "en" => Some("Um, well, uh, I I don't know. They was, no, they is, uh, eating a apples, um, and it have rained."),
        _ => None,
    }
}

/// Written without spaces: each sign is a word here.
fn unspaced(lang: &str) -> bool {
    matches!(lang, "zh" | "yue" | "ja" | "th" | "lo" | "my" | "km")
}

/// A piece of a word, as Whisper wrote it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Token {
    pub bytes: Vec<u8>,
    pub p: f32,
    /// Where it ends, in samples from the start of what was heard.
    pub end: usize,
}

/// What hears a part: Whisper, or a stand-in (tests). `None`: stopped.
pub(super) trait Hears {
    fn speech(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>, String>;
    fn tokens(&mut self, audio: &[f32]) -> Result<Option<Vec<Token>>, String>;
}

/// The stretches of a recording with something in them: its speech, and
/// the silences around it up to `KEPT` on each side.
fn stretches(len: usize, speech: &[(usize, usize)]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for &(a, b) in speech {
        let r = a.saturating_sub(KEPT)..(b + KEPT).min(len);
        match out.last_mut() {
            Some(l) if r.start <= l.end => l.end = l.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// One stretch in parts of at most `most`, end to end: cut in the longest
/// pause there is, else where it's quietest.
fn cut(audio: &[f32], speech: &[(usize, usize)], stretch: Range<usize>, most: usize) -> Vec<Range<usize>> {
    let (mut out, mut rest) = (Vec::new(), stretch);
    while rest.len() > most {
        let (from, to) = (rest.start + LEAST.min(most / 4), rest.start + most);
        let pause = speech
            .windows(2)
            .map(|w| (w[0].1, w[1].0))
            .filter(|&(a, b)| b > a && (from..=to).contains(&((a + b) / 2)))
            .max_by_key(|&(a, b)| b - a);
        let at = match pause {
            Some((a, b)) => (a + b) / 2,
            None => quietest(&audio[..to], from.max(to - (most / 3).min(super::RATE * 8))).min(to),
        };
        out.push(rest.start..at);
        rest.start = at;
    }
    out.push(rest);
    out
}

/// The sounds in `r` with a silence of `GAP` or more between them: all
/// that's not much quieter than its loudest. Never empty.
fn sounds(audio: &[f32], r: Range<usize>) -> Vec<Range<usize>> {
    const W: usize = RATE / 50;
    let r = r.start.min(audio.len())..r.end.min(audio.len());
    let loud: Vec<f32> = audio[r.clone()].chunks(W).map(crate::rms_db).collect();
    let floor = loud.iter().copied().fold(-140., f32::max) - 25.;
    let mut out: Vec<Range<usize>> = Vec::new();
    for i in (0..loud.len()).filter(|i| loud[*i] >= floor) {
        let (a, b) = (r.start + i * W, (r.start + (i + 1) * W).min(r.end));
        match out.last_mut() {
            Some(l) if a - l.end < GAP => l.end = b,
            _ => out.push(a..b),
        }
    }
    if out.is_empty() { vec![r] } else { out }
}

/// Letters or digits in it: not only a comma or a stop.
fn says(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

/// The words `tokens` spell, for the part of the recording `part` they
/// were heard in.
fn words(tokens: &[Token], audio: &[f32], part: &Range<usize>, unspaced: bool) -> Vec<HeardWord> {
    struct Raw {
        text: String,
        sure: f32,
        end: usize,
    }
    let mut raws: Vec<Raw> = Vec::new();
    // A sign's bytes can come in several tokens.
    let mut held: Vec<u8> = Vec::new();
    let (mut sure, mut fresh) = (1f32, true);
    for (i, t) in tokens.iter().enumerate() {
        held.extend_from_slice(&t.bytes);
        sure = sure.min(t.p);
        let whole = std::str::from_utf8(&held).is_ok();
        if !whole && i + 1 < tokens.len() {
            continue;
        }
        let s = String::from_utf8_lossy(&held).into_owned();
        held.clear();
        // How sure it was of a comma says nothing of the word.
        let p = if says(&s) { std::mem::replace(&mut sure, 1.) } else { sure = 1.; 1. };
        fresh |= s.starts_with(char::is_whitespace) || (unspaced && says(&s));
        let s = s.trim();
        if s.is_empty() {
            continue;
        }
        // A comma goes with the word before it.
        match raws.last_mut() {
            Some(w) if !fresh => {
                w.text.push_str(s);
                w.sure = w.sure.min(p);
                if says(s) {
                    w.end = t.end;
                }
            }
            _ => raws.push(Raw { text: s.into(), sure: p, end: t.end }),
        }
        fresh = false;
    }
    let secs = |n: usize| n as f32 / RATE as f32;
    let mut at = part.start;
    let mut out: Vec<HeardWord> = Vec::new();
    for w in raws {
        let end = (part.start + w.end).clamp(at, part.end);
        let heard = sounds(audio, at..end);
        // After a pause: what sounds before it is still the word before.
        let own = heard.iter().rposition(|s| s.len() >= CLICK).unwrap_or(heard.len() - 1);
        if let Some(before) = out.last_mut().filter(|_| own > 0 && heard[0].start < at + GAP) {
            before.end = secs(heard[0].end);
        }
        at = end;
        out.push(HeardWord { text: w.text, glued: unspaced, start: secs(heard[own].start), end: secs(heard[own].end), sure: w.sure });
    }
    out
}

/// A part heard; again in two halves when it may not all have been written.
fn hear_part(ears: &mut dyn Hears, audio: &[f32], speech: &[(usize, usize)], part: Range<usize>, unspaced: bool) -> Result<Option<Vec<HeardWord>>, String> {
    let Some(tokens) = ears.tokens(&audio[part.clone()])? else { return Ok(None) };
    if tokens.len() >= FULL && part.len() > RATE * 6 {
        let mut out = Vec::new();
        for half in cut(audio, speech, part.clone(), part.len() * 2 / 3) {
            let Some(w) = hear_part(ears, audio, speech, half, unspaced)? else { return Ok(None) };
            out.extend(w);
        }
        return Ok(Some(out));
    }
    Ok(Some(words(&tokens, audio, &part, unspaced)))
}

/// All of `audio`, `progress` told how much is done (0 to 1).
fn hear_all(ears: &mut dyn Hears, audio: &[f32], unspaced: bool, stop: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<Option<Vec<HeardWord>>, String> {
    let speech = ears.speech(audio)?;
    let parts: Vec<_> = stretches(audio.len(), &speech).into_iter().flat_map(|s| cut(audio, &speech, s, MOST)).collect();
    let mut out = Vec::new();
    for part in parts {
        if stop.load(SeqCst) {
            return Ok(None);
        }
        let end = part.end;
        let Some(w) = hear_part(ears, audio, &speech, part, unspaced)? else { return Ok(None) };
        out.extend(w);
        progress(end as f32 / audio.len().max(1) as f32);
        // A mic that waits for the model gets its turn.
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Ok((!stop.load(SeqCst)).then_some(out))
}

struct Exact<'a> {
    whisper: Whisper<'a>,
    stop: &'a AtomicBool,
}

impl Hears for Exact<'_> {
    fn speech(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>, String> {
        self.whisper.speech_over(audio, THRESHOLD)
    }

    fn tokens(&mut self, audio: &[f32]) -> Result<Option<Vec<Token>>, String> {
        use whisper_rs::{FullParams, SamplingStrategy};
        let len = audio.len();
        // As in `words`: it does badly under a second.
        let mut audio = audio.to_vec();
        audio.resize(len.max(RATE * 11 / 10), 0.);
        let mut p = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1. });
        p.set_language(Some(self.whisper.lang));
        p.set_no_context(true);
        p.set_no_timestamps(true);
        p.set_suppress_nst(true);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        // Else it leaves out, without a word, what it takes for no speech.
        p.set_no_speech_thold(1.);
        if let Some(before) = messy(self.whisper.lang) {
            p.set_initial_prompt(before);
        }
        // SAFETY: as in `words`: `stop` outlives the call.
        unsafe {
            p.set_abort_callback(Some(should_stop));
            p.set_abort_callback_user_data(self.stop as *const AtomicBool as *mut c_void);
        }
        let stop = self.stop;
        let heard = self.whisper.with(|m| {
            let done = m.state.full(p, &audio);
            if super::QUITTING.load(SeqCst) || stop.load(SeqCst) {
                return Ok(None);
            }
            done.map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for s in m.state.as_iter() {
                for i in 0..s.n_tokens() {
                    let Some(t) = s.get_token(i) else { continue };
                    if t.token_id() >= m._context.token_eot() {
                        continue;
                    }
                    let d = t.token_data();
                    // whisper.cpp gives a token the moment its next one
                    // begins; the last has none after it (-1).
                    let end = usize::try_from(d.t_dtw).map_or(len, |t| t * RATE / 100).min(len);
                    out.push(Token { bytes: t.to_bytes().map_err(|e| e.to_string())?.to_vec(), p: d.p, end });
                }
            }
            Ok(Some(out))
        })?;
        Ok(heard.flatten())
    }
}

/// The recording at `path`, in one channel at Whisper's rate; `None` when
/// stopped.
fn samples(path: &Path, stop: &AtomicBool) -> Result<Option<Vec<f32>>, SpeechError> {
    let (mut out, mut resampler) = (Vec::new(), None::<Resampler>);
    let whole = crate::mac::read_samples(path, &mut |mono, rate| {
        resampler.get_or_insert_with(|| Resampler::new(rate)).push(mono, &mut out);
        !stop.load(SeqCst)
    })
    .map_err(SpeechError::Backend)?;
    if let Some(r) = &mut resampler {
        // The last samples are still in its window.
        r.push(&vec![0.; Resampler::half(r.ratio)], &mut out);
    }
    Ok(whole.then_some(out))
}

/// See `crate::transcribe`.
pub(crate) fn transcribe(path: &Path, locale: &str, folder: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<Option<Vec<HeardWord>>, SpeechError> {
    let (model, detector) = files(folder).ok_or(SpeechError::NoModel)?;
    let lang = language(locale).ok_or_else(|| SpeechError::UnsupportedLanguage(locale.to_string()))?;
    let Some(audio) = samples(path, stop)? else { return Ok(None) };
    let whisper = Whisper { model: &model, detector: &detector, lang: &lang, timed: true };
    used(|| {
        let done = hear_all(&mut Exact { whisper, stop }, &audio, unspaced(&lang), stop, progress);
        if done.is_err() {
            // Said here: the mic's next start needn't say it again.
            super::FAILED.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        done
    })
    .map_err(SpeechError::Backend)
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
