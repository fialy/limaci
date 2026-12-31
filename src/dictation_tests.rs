//! A dictation's last words coming after its button was let go.

use super::*;

#[test]
fn words_follow_what_was_there() {
    let mut d = Dictations::default();
    let a = d.start("Ask:".into());
    assert_eq!(d.heard(a, "one", false, "Ask:").unwrap(), "Ask: one");
    assert_eq!(d.heard(a, "one two", true, "Ask: one").unwrap(), "Ask: one two");
    assert!(!d.waiting());
}

#[test]
fn what_is_typed_before_the_last_words_stays() {
    let mut d = Dictations::default();
    let a = d.start(String::new());
    d.heard(a, "one", false, "");
    assert_eq!(d.heard(a, "one two", true, "one, typed").unwrap(), "one two, typed");
    // Nothing heard yet when it was typed.
    let b = d.start(String::new());
    assert_eq!(d.heard(b, "said", true, "typed").unwrap(), "said typed");
}

#[test]
fn the_next_dictation_neither_repeats_nor_loses_the_last_ones_words() {
    let mut d = Dictations::default();
    let a = d.start(String::new());
    d.heard(a, "one", false, "");
    let b = d.start("one".into());
    assert_eq!(d.heard(b, "three", false, "one").unwrap(), "one three");
    assert_eq!(d.heard(a, "one two", true, "one three").unwrap(), "one two three");
    assert_eq!(d.heard(b, "three four", true, "one two three").unwrap(), "one two three four");
    assert!(!d.waiting());
}

#[test]
fn after_sending_the_last_words_dont_fill_the_composer_again() {
    let mut d = Dictations::default();
    let a = d.start(String::new());
    d.heard(a, "one", false, "");
    d.sent();
    assert_eq!(d.heard(a, "one two", true, ""), None);
}

/// Corrected before the last words are in: the correction stays, and so do
/// the words.
#[test]
fn a_correction_meanwhile_loses_no_words() {
    let mut d = Dictations::default();
    let a = d.start("Explian".into());
    d.heard(a, "this", false, "Explian");
    assert_eq!(d.heard(a, "this note", false, "Explain this").unwrap(), "Explain this note");
    assert_eq!(d.heard(a, "this note please", true, "Explain this note").unwrap(), "Explain this note please");
    // Typed on, and the mic pressed again.
    let b = d.start(String::new());
    d.heard(b, "one", false, "");
    let c = d.start("one, or".into());
    assert_eq!(d.heard(b, "one two", true, "one, or").unwrap(), "one, or two");
    assert_eq!(d.heard(c, "three", true, "one, or two").unwrap(), "one, or two three");
}

#[test]
fn nothing_heard_changes_nothing() {
    let mut d = Dictations::default();
    let a = d.start(String::new());
    assert_eq!(d.heard(a, "", true, "typed").unwrap(), "typed");
}

/// Return pressed, then cleared or changed: it isn't sent by itself.
#[test]
fn a_change_after_return_calls_it_off() {
    let mut d = Dictations::default();
    let a = d.start(String::new());
    d.heard(a, "delete all", false, "");
    d.send = true;
    d.heard(a, "delete all my old notes", true, "");
    assert!(!d.send);
}
