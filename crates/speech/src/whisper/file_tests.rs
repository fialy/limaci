use super::*;

/// Hears a "wN" for each tenth of a second that's loud, N counting up in
/// the samples themselves (`numbered`), so a lost or doubled one shows.
#[derive(Default)]
struct Fake {
    given: Vec<usize>,
    /// Writes no more than so many tokens, as Whisper.
    room: Option<usize>,
    stop_at: Option<usize>,
}

const TENTH: usize = RATE / 10;

impl Hears for Fake {
    fn speech(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>, String> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, w) in audio.chunks(TENTH).enumerate() {
            if w.iter().any(|s| *s != 0.) {
                match out.last_mut() {
                    Some(l) if l.1 == i * TENTH => l.1 += w.len(),
                    _ => out.push((i * TENTH, i * TENTH + w.len())),
                }
            }
        }
        Ok(out)
    }

    fn tokens(&mut self, audio: &[f32]) -> Result<Option<Vec<Token>>, String> {
        self.given.push(audio.len());
        if self.stop_at.is_some_and(|n| self.given.len() >= n) {
            return Ok(None);
        }
        let mut out: Vec<Token> = Vec::new();
        let mut last = 0.;
        for (i, s) in audio.iter().enumerate() {
            if *s != 0. && *s != last {
                last = *s;
                out.push(Token { bytes: format!(" w{}", (s * 10_000.).round()).into_bytes(), p: 0.9, end: i + TENTH });
            }
        }
        out.truncate(self.room.unwrap_or(usize::MAX));
        Ok(Some(out))
    }
}

/// `parts` (seconds, loud): each loud tenth has its own number.
fn numbered(parts: &[(f32, bool)]) -> Vec<f32> {
    let mut n = 0;
    let mut out = Vec::new();
    for &(secs, loud) in parts {
        for _ in 0..(secs * 10.).round() as usize {
            n += usize::from(loud);
            out.extend(std::iter::repeat_n(if loud { n as f32 / 10_000. } else { 0. }, TENTH));
        }
    }
    out
}

fn all(ears: &mut Fake, audio: &[f32]) -> (Vec<HeardWord>, Vec<f32>) {
    let mut done = Vec::new();
    let w = hear_all(ears, audio, false, &AtomicBool::new(false), &mut |p| done.push(p)).unwrap().unwrap();
    (w, done)
}

/// Every tenth once, in order, each where it is in the recording.
fn complete(w: &[HeardWord], audio: &[f32]) {
    let want: Vec<(String, f32)> = audio
        .iter()
        .step_by(TENTH)
        .enumerate()
        .filter(|(_, s)| **s != 0.)
        .map(|(i, s)| (format!("w{}", (s * 10_000.).round()), i as f32 / 10.))
        .collect();
    assert_eq!(w.iter().map(|w| &w.text).collect::<Vec<_>>(), want.iter().map(|w| &w.0).collect::<Vec<_>>());
    for (h, (_, at)) in w.iter().zip(want) {
        assert!((h.end - at - 0.1).abs() < 0.03 && h.start <= h.end && h.start > at - 0.15, "{h:?} is at {at}");
    }
}

#[test]
fn a_long_recording_loses_and_doubles_nothing_where_its_cut() {
    for parts in [
        // Pauses; none at all; a long silence, first and in the middle.
        (0..30).flat_map(|_| [(4., true), (0.6, false)]).collect::<Vec<_>>(),
        vec![(100., true)],
        vec![(12., false), (3., true), (30., false), (40., true), (0.2, false), (9., true), (5., false)],
        vec![(0.3, true)],
    ] {
        let audio = numbered(&parts);
        let mut ears = Fake::default();
        let (w, done) = all(&mut ears, &audio);
        complete(&w, &audio);
        assert!(ears.given.iter().all(|n| *n <= MOST), "{:?}", ears.given);
        assert!(done.windows(2).all(|d| d[0] < d[1]) && done.iter().all(|d| (0. ..=1.).contains(d)), "{done:?}");
    }
}

#[test]
fn its_cut_in_a_pause_not_in_a_word() {
    let audio = numbered(&[(20., true), (0.6, false), (20., true)]);
    let speech = Fake::default().speech(&audio).unwrap();
    let parts = cut(&audio, &speech, 0..audio.len(), MOST);
    assert_eq!(parts, [0..203 * TENTH, 203 * TENTH..406 * TENTH]);
}

/// So much said in one part that Whisper ran out of room.
#[test]
fn a_part_that_filled_up_is_heard_again_in_halves() {
    let audio = numbered(&[(11.4, true), (0.1, false), (11.5, true)]);
    let mut ears = Fake { room: Some(FULL), ..Default::default() };
    let (w, _) = all(&mut ears, &audio);
    complete(&w, &audio);
}

#[test]
fn silence_has_no_words_and_isnt_given_to_whisper() {
    let mut ears = Fake::default();
    let (w, _) = all(&mut ears, &numbered(&[(40., false)]));
    assert!(w.is_empty() && ears.given.is_empty());
}

#[test]
fn stopped_it_gives_nothing() {
    let audio = numbered(&[(100., true)]);
    let mut ears = Fake { stop_at: Some(2), ..Default::default() };
    assert_eq!(hear_all(&mut ears, &audio, false, &AtomicBool::new(false), &mut |_| {}), Ok(None));
    let mut ears = Fake::default();
    assert_eq!(hear_all(&mut ears, &audio, false, &AtomicBool::new(true), &mut |_| {}), Ok(None));
    assert!(ears.given.is_empty());
}

fn spelled(tokens: &[(&[u8], f32)], unspaced: bool) -> Vec<(String, f32)> {
    let tokens: Vec<Token> = tokens.iter().enumerate().map(|(i, (b, p))| Token { bytes: b.to_vec(), p: *p, end: (i + 1) * 100 }).collect();
    let audio = vec![0.1; tokens.len() * 100];
    words(&tokens, &audio, &(0..audio.len()), unspaced).into_iter().map(|w| (w.text, w.sure)).collect()
}

/// Repeats, "uh"s and mistakes come out as they came in; a word is as sure
/// as its least sure piece, whatever its comma.
#[test]
fn words_are_as_whisper_wrote_them() {
    let got = spelled(&[(b" ik", 0.9), (b" ik", 0.7), (b" heb", 0.95), (b"t", 0.4), (b",", 0.1), (b" eh", 0.6), (b"...", 0.2), (b" \xe2\x82\xac", 0.9), (b"5", 0.8)], false);
    assert_eq!(got, [("ik".into(), 0.9), ("ik".into(), 0.7), ("hebt,".into(), 0.4), ("eh...".into(), 0.6), ("\u{20ac}5".into(), 0.8)]);
}

#[test]
fn a_letter_in_two_tokens_is_one_letter() {
    let got = spelled(&[(b" caf", 0.9), (b"\xc3", 0.5), (b"\xa9", 0.8), (b" nu", 0.9)], false);
    assert_eq!(got, [("caf\u{e9}".into(), 0.5), ("nu".into(), 0.9)]);
}

#[test]
fn without_spaces_each_sign_is_a_word() {
    let got = spelled(&["\u{6211}".as_bytes(), "\u{53bb}".as_bytes(), "\u{3002}".as_bytes()].map(|b| (b, 0.9)), true);
    assert_eq!(got.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ["\u{6211}", "\u{53bb}\u{3002}"]);
}

#[test]
fn a_words_place_is_where_it_sounds() {
    let audio = [vec![0.; RATE], vec![0.5; RATE / 2], vec![0.; RATE]].concat();
    let one = |r: Vec<Range<usize>>| (r.len(), r[0].clone());
    assert_eq!(one(sounds(&audio, 0..audio.len())), (1, RATE..RATE * 3 / 2));
    assert_eq!(one(sounds(&[], 0..0)), (1, 0..0));
}

/// Whisper ends a word a little early: its last sound falls to the next
/// one, which came a second later.
#[test]
fn a_word_after_a_pause_begins_after_it() {
    let q = |secs: f32, loud: f32| vec![loud; (secs * RATE as f32) as usize];
    let audio = [q(0.5, 0.5), q(1., 0.), q(0.4, 0.5), q(0.4, 0.), q(0.02, 0.5), q(0.2, 0.)].concat();
    let at = |secs: f32| (secs * RATE as f32) as usize;
    let tokens = [Token { bytes: b" groot".to_vec(), p: 1., end: at(0.3) }, Token { bytes: b" tuin".to_vec(), p: 1., end: at(2.52) }];
    let w = words(&tokens, &audio, &(0..audio.len()), false);
    let near = |a: f32, b: f32| (a - b).abs() < 0.03;
    assert!(near(w[0].start, 0.) && near(w[0].end, 0.5), "{w:?}");
    assert!(near(w[1].start, 1.5) && near(w[1].end, 1.9), "a click is no word: {w:?}");
}

#[test]
fn only_dutch_and_english_are_told_of_hesitations() {
    assert!(messy("nl").unwrap().contains("hebt een groot tuin"));
    assert!(messy("en").unwrap().contains("eating a apples"));
    assert_eq!(messy("de"), None);
}

#[test]
fn a_files_samples_in_one_channel_at_whispers_rate() {
    let path = std::env::temp_dir().join(format!("lskills-samples-{}.wav", std::process::id()));
    // One second in stereo: left a tone, right silence.
    let rate = 44_100u32;
    let data: Vec<u8> = (0..rate).flat_map(|i| [((i as f32 * 0.05).sin() * 16_000.) as i16, 0]).flat_map(i16::to_le_bytes).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 2, 0]);
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 4).to_le_bytes());
    wav.extend([4, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(&data);
    std::fs::write(&path, &wav).unwrap();
    let s = samples(&path, &AtomicBool::new(false)).unwrap().unwrap();
    assert!(s.len().abs_diff(RATE) < 10, "{}", s.len());
    // Half of a 16000/32768 tone.
    assert!((crate::rms_db(&s) + 15.2).abs() < 0.5, "{}", crate::rms_db(&s));
    assert_eq!(samples(&path, &AtomicBool::new(true)).unwrap(), None);
    std::fs::write(&path, b"no sound").unwrap();
    assert!(samples(&path, &AtomicBool::new(false)).is_err());
    std::fs::remove_file(&path).unwrap();
}

/// The real model, by hand: `LSK_WHISPER=<folder of models>
/// LSK_WHISPER_FILE=<recording> LSK_WHISPER_LANG=nl cargo test -p
/// learning_skills_speech real_file -- --ignored --nocapture`. A line for
/// each word: from, to, how sure, and the word.
#[test]
#[ignore = "needs the models"]
fn real_file() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
    let (path, folder) = (var("LSK_WHISPER_FILE"), var("LSK_WHISPER"));
    let t = std::time::Instant::now();
    let audio = samples(Path::new(&path), &AtomicBool::new(false)).unwrap().unwrap();
    println!("# {:.1} s of sound, read in {:.2} s", audio.len() as f32 / RATE as f32, t.elapsed().as_secs_f32());
    for round in ["first", "again"] {
        let t = std::time::Instant::now();
        let w = transcribe(Path::new(&path), &var("LSK_WHISPER_LANG"), Path::new(&folder), &AtomicBool::new(false), &mut |p| println!("# {p:.2}")).unwrap().unwrap();
        println!("# {round}: {} words in {:.2} s", w.len(), t.elapsed().as_secs_f32());
        for w in w {
            println!("{:.2}\t{:.2}\t{:.2}\t{}", w.start, w.end, w.sure, w.text);
        }
    }
}
