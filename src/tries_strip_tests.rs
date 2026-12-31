//! How loud a recording was, whoever asks; and the words.

use super::{BARS, Heard, recording_words};
use std::time::{Duration, Instant};

/// A note's clock and the video window ask at their own times: the bars
/// are the same.
#[test]
fn the_bars_are_by_time_not_by_who_asks() {
    let t = Instant::now();
    let at = |ms: u64| t + Duration::from_millis(ms);
    let heard = |steps: &[u64]| {
        let mut all: Vec<u64> = steps.iter().flat_map(|s| (0..1000).step_by(*s as usize)).collect();
        all.sort();
        let mut h = Heard::default();
        for ms in all {
            h.hear(Some(-20.), at(ms));
        }
        h.live(1., at(1000))
    };
    let (note, both) = (heard(&[100]), heard(&[50, 100]));
    assert_eq!((note.bars.len(), both.bars.len(), heard(&[50]).bars.len()), (10, 10, 10));
    assert_eq!(note, both);
    assert_eq!((note.since, note.now.is_some()), (Duration::from_secs(1), true));
}

/// A bar is the loudest of its time; the level sinks slowly, as fast
/// however often it's asked; one that can't be told has no bars.
#[test]
fn a_bar_is_the_loudest_and_the_level_sinks() {
    let t = Instant::now();
    let at = |ms: u64| t + Duration::from_millis(ms);
    let mut h = Heard::default();
    for (ms, db) in [(0, -50.), (50, -10.), (100, -50.), (150, -50.)] {
        h.hear(Some(db), at(ms));
    }
    let l = h.live(0., at(150));
    assert_eq!(l.bars, [1., 0.]);
    assert!((l.now.unwrap() - 0.64).abs() < 0.001, "{l:?}");
    h.hear(Some(-50.), at(150));
    assert!((h.live(0., at(150)).now.unwrap() - 0.64).abs() < 0.001, "asked twice at once");
    h.hear(None, at(200));
    assert_eq!((h.live(0., at(200)).now, h.live(0., at(200)).bars.len()), (None, 2));
    for i in 0..BARS as u64 + 5 {
        h.hear(Some(-30.), at(300 + i * 100));
    }
    assert_eq!(h.live(0., at(0)).bars.len(), BARS);
}

#[test]
fn the_words() {
    assert_eq!((recording_words(Some(2), 4.9), recording_words(None, 62.)), ("Recording try 2, 0:04".into(), "Recording 1:02".into()));
}
