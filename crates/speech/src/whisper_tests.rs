use super::*;

/// Hears a "word" for each stretch of loud samples: its length in tenths
/// of a second. Keeps what it was given.
#[derive(Default)]
struct Fake {
    given: Vec<(usize, bool)>,
    fail: bool,
}

impl Ears for Fake {
    fn speech(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>, String> {
        if self.fail {
            return Err("broken".into());
        }
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, w) in audio.chunks(RATE / 10).enumerate() {
            if crate::rms_db(w) > -40. {
                let (a, b) = (i * RATE / 10, (i * RATE / 10 + w.len()).min(audio.len()));
                match out.last_mut() {
                    Some(l) if l.1 == a => l.1 = b,
                    _ => out.push((a, b)),
                }
            }
        }
        Ok(out)
    }

    fn words(&mut self, audio: &[f32], stop: Option<&AtomicBool>) -> Result<Option<String>, String> {
        self.given.push((audio.len(), stop.is_none()));
        if stop.is_some_and(|s| s.load(SeqCst)) {
            return Ok(None);
        }
        let speech = self.speech(audio)?;
        Ok(Some(speech.iter().map(|(a, b)| format!("w{}", (b - a).div_ceil(RATE / 10))).collect::<Vec<_>>().join(" ")))
    }
}

/// `secs` of a loud tone or of silence, at Whisper's rate.
fn sound(secs: f32, loud: bool) -> Vec<f32> {
    (0..(secs * RATE as f32) as usize).map(|i| if loud { (i as f32 * 0.2).sin() * 0.5 } else { 0. }).collect()
}

/// `parts` (seconds, loud), heard each time enough has come.
fn heard(ears: &mut Fake, parts: &[(f32, bool)]) -> Vec<Transcript> {
    let all: Vec<f32> = parts.iter().flat_map(|&(s, loud)| sound(s, loud)).collect();
    let (go, mut h, mut out) = (AtomicBool::new(false), Hearing::default(), Vec::new());
    for b in all.chunks(RATE / 10) {
        h.audio.extend_from_slice(b);
        if h.due()
            && let Some(text) = h.hear(ears, false, &go).unwrap()
        {
            out.push(Transcript { text, is_final: false });
        }
    }
    out.push(Transcript { text: h.hear(ears, true, &go).unwrap().unwrap(), is_final: true });
    out
}

/// The whole session at once, as when the model was still loading.
fn heard_late(ears: &mut Fake, parts: &[(f32, bool)]) -> Vec<Transcript> {
    let (mic_tx, mic) = async_channel::unbounded();
    let (tx, rx) = async_channel::unbounded();
    for &(s, loud) in parts {
        mic_tx.try_send(sound(s, loud)).unwrap();
    }
    mic_tx.close();
    if let Err(e) = run(ears, &mic, RATE as f64, &AtomicBool::new(true), &tx) {
        let _ = tx.try_send(Transcript { text: e, is_final: true });
    }
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn words_come_while_talking_and_one_final_at_the_end() {
    let got = heard(&mut Fake::default(), &[(3., true), (1., false), (2., true)]);
    let (last, partials) = got.split_last().unwrap();
    assert!(last.is_final);
    assert!(partials.iter().all(|t| !t.is_final));
    assert!(partials.len() >= 4, "{partials:?}");
    assert_eq!(last.text.split(' ').count(), 2, "{last:?}");
}

/// A pause says nothing new: the quiz takes 1.5 s without a new partial as
/// the answer's end.
#[test]
fn a_pause_brings_no_partials() {
    let short = heard(&mut Fake::default(), &[(3., true), (2., false)]).len();
    let long = heard(&mut Fake::default(), &[(3., true), (25., false)]).len();
    assert_eq!(short, long);
}

/// Live stops the mic after a pause: by then the final has been heard, and
/// nothing is heard again for it.
#[test]
fn after_a_pause_the_final_is_there_at_once() {
    let mut ears = Fake::default();
    let mut h = Hearing::default();
    let go = AtomicBool::new(false);
    for part in [sound(3., true), sound(0.7, false), sound(0.7, false), sound(0.6, false)] {
        h.audio.extend(part);
        h.hear(&mut ears, false, &go).unwrap();
    }
    assert!(ears.given.last().unwrap().1, "with care, in the pause: {:?}", ears.given);
    let before = ears.given.len();
    assert_eq!(h.hear(&mut ears, true, &go).unwrap().as_deref(), Some("w30"));
    assert_eq!(ears.given.len(), before);
    // Without a pause, the end is heard with care.
    h.audio.extend(sound(1., true));
    assert_eq!(h.hear(&mut ears, true, &go).unwrap().as_deref(), Some("w30 w10"));
    assert!(ears.given.last().unwrap().1);
}

/// Live left on without a word for minutes: the sound kept stays short.
#[test]
fn a_long_pause_isnt_kept() {
    let (mut ears, mut h, go) = (Fake::default(), Hearing::default(), AtomicBool::new(false));
    h.audio.extend(sound(3., true));
    for _ in 0..100 {
        h.audio.extend(sound(0.7, false));
        h.hear(&mut ears, false, &go).unwrap();
        assert!(h.audio.len() <= RATE * 6, "{}", h.audio.len());
    }
    h.audio.extend(sound(1., true));
    assert_eq!(h.hear(&mut ears, true, &go).unwrap().as_deref(), Some("w30 w10"));
}

#[test]
fn silence_is_never_given_to_whisper() {
    let mut ears = Fake::default();
    let got = heard(&mut ears, &[(40., false)]);
    assert!(ears.given.is_empty(), "{:?}", ears.given);
    assert_eq!(got.len(), 1);
    assert!(got[0].is_final && got[0].text.is_empty());
}

/// Two minutes of talk with pauses: nothing is lost, no part given is
/// longer than Whisper hears at once, and the text never loses words.
#[test]
fn a_long_talk_is_settled_at_its_pauses() {
    let mut ears = Fake::default();
    let parts: Vec<(f32, bool)> = (0..30).flat_map(|_| [(4., true), (0.6, false)]).collect();
    let got = heard(&mut ears, &parts);
    let words = |t: &Transcript| t.text.split(' ').count();
    assert_eq!(words(got.last().unwrap()), 30, "{:?}", got.last());
    let most = ears.given.iter().map(|g| g.0).max().unwrap();
    assert!(most < RATE * 30, "{} s", most / RATE);
    for w in got.windows(2) {
        assert!(words(&w[1]) >= words(&w[0]), "{w:?}");
    }
}

#[test]
fn a_long_talk_without_a_pause_is_settled_too() {
    let mut ears = Fake::default();
    let got = heard(&mut ears, &[(100., true)]);
    let most = ears.given.iter().map(|g| g.0).max().unwrap();
    assert!(most < RATE * 30, "{} s", most / RATE);
    let tenths: usize = got.last().unwrap().text.split(' ').map(|w| w[1..].parse::<usize>().unwrap()).sum();
    assert!((995..=1010).contains(&tenths), "{tenths}: all of it heard once");
}

/// Talked for a minute and let go before the model was there: only a
/// final, with all of it.
#[test]
fn what_was_said_while_the_model_loaded_isnt_lost() {
    let mut ears = Fake::default();
    let parts: Vec<(f32, bool)> = (0..15).flat_map(|_| [(4., true), (0.6, false)]).collect();
    let got = heard_late(&mut ears, &parts);
    assert_eq!(got.len(), 1);
    assert!(got[0].is_final);
    assert_eq!(got[0].text.split(' ').count(), 15, "{got:?}");
    assert!(ears.given.iter().all(|g| g.0 < RATE * 30 && g.1), "{:?}", ears.given);
}

#[test]
fn a_long_silence_is_cut_short_and_the_words_around_it_stay() {
    let mut audio = [sound(3., false), sound(1., true), sound(20., false), sound(2., true)].concat();
    let mut speech = Fake::default().speech(&audio).unwrap();
    shorten(&mut audio, &mut speech);
    assert_eq!(speech.len(), 2);
    assert_eq!(speech, Fake::default().speech(&audio).unwrap(), "the places follow the cut");
    assert_eq!(audio.len(), RATE * 5);
}

#[test]
fn a_failure_ends_it_with_what_went_wrong() {
    let got = heard_late(&mut Fake { fail: true, ..Fake::default() }, &[(3., true)]);
    assert_eq!(got.len(), 1);
    assert!(got[0].is_final && got[0].text == "broken");
}

#[test]
fn it_ends_when_nobody_listens() {
    let (mic_tx, mic) = async_channel::unbounded();
    let (tx, rx) = async_channel::unbounded();
    drop(rx);
    mic_tx.try_send(sound(3., true)).unwrap();
    let mut ears = Fake::default();
    // The mic is still open: it would wait for more for ever.
    run(&mut ears, &mic, RATE as f64, &AtomicBool::new(false), &tx).unwrap();
    assert!(ears.given.is_empty());
}

/// A tone of `hz` from a mic at `rate`, in uneven buffers: its level after.
fn resampled(rate: f64, hz: f64) -> (usize, f32) {
    let tone: Vec<f32> = (0..rate as usize).map(|i| (i as f64 / rate * hz * std::f64::consts::TAU).sin() as f32).collect();
    let (mut r, mut out) = (Resampler::new(rate), Vec::new());
    for b in tone.chunks(1021) {
        r.push(b, &mut out);
    }
    (out.len(), crate::rms_db(&out[200..out.len() - 200]))
}

#[test]
fn the_mics_rate_becomes_whispers() {
    for rate in [16_000., 24_000., 44_100., 48_000.] {
        let (n, db) = resampled(rate, 440.);
        assert!((RATE - 60..=RATE).contains(&n), "{rate}: {n}");
        assert!((db + 3.).abs() < 0.3, "{rate}: speech keeps its level, {db}");
    }
    let (_, db) = resampled(48_000., 11_000.);
    assert!(db < -40., "above 8 kHz is gone, not folded back: {db}");
}

#[test]
fn a_language_tag_as_whisper_names_it() {
    assert_eq!(language("nl-NL").as_deref(), Some("nl"));
    assert_eq!(language("en-GB").as_deref(), Some("en"));
    assert_eq!(language("en_US").as_deref(), Some("en"));
    assert_eq!(language("nb-NO").as_deref(), Some("no"));
    assert_eq!(language("xx-XX"), None);
    assert_eq!(language(""), None);
    assert_eq!(language("n\0l"), None);
}

/// The real model, by hand: `LSK_WHISPER=<folder of models>
/// LSK_WHISPER_WAV=<16 kHz mono WAV> LSK_WHISPER_LANG=nl cargo test -p
/// learning_skills_speech real_whisper -- --ignored --nocapture`. The clip is
/// played to it at the speed it was said; each line says when it came.
#[test]
#[ignore = "needs the models"]
fn real_whisper() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
    let (model, detector) = files(Path::new(&var("LSK_WHISPER"))).expect("the models");
    let wav = std::fs::read(var("LSK_WHISPER_WAV")).unwrap();
    let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    let samples: Vec<f32> = wav[at..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.).collect();
    let lang = var("LSK_WHISPER_LANG");
    for round in ["loading", "loaded"] {
        let (mic_tx, mic) = async_channel::unbounded();
        let (tx, rx) = async_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let t0 = std::time::Instant::now();
        let (samples, stopped) = (samples.clone(), stop.clone());
        let speaker = std::thread::spawn(move || {
            for b in samples.chunks(RATE / 10) {
                std::thread::sleep(Duration::from_millis(100));
                mic_tx.try_send(b.to_vec()).unwrap();
            }
            stopped.store(true, SeqCst);
            mic_tx.close();
            std::time::Instant::now()
        });
        let (model, detector, lang) = (model.clone(), detector.clone(), lang.clone());
        let hearing = std::thread::spawn(move || hear(&model, &detector, &lang, &mic, RATE as f64, &stop, &tx).unwrap());
        while let Ok(t) = rx.recv_blocking() {
            println!("{round} {:5.1}s {} {}", t0.elapsed().as_secs_f32(), if t.is_final { "FINAL" } else { "  ..." }, t.text);
        }
        println!("{round}: final {:.2} s after the mic stopped", speaker.join().unwrap().elapsed().as_secs_f32());
        hearing.join().unwrap();
    }
}
