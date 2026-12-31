//! What a chat used: added up as reported, each chat its own.

use super::*;
use core::prelude::v1::test;

fn spent(tokens_in: u64, tokens_out: u64, cost: Option<f64>) -> Spent {
    Spent { model: "M".into(), cost, tokens_in, tokens_out, unknown: false }
}

#[test]
fn amounts_are_never_rounded_up_to_a_cent() {
    for (d, words) in [(0., "$0"), (0.00004, "less than $0.0001"), (0.0007, "$0.0007"), (0.0113, "$0.0113"), (0.5, "$0.5000"), (1.204, "$1.20")] {
        assert_eq!(exact(d), words, "{d}");
    }
    assert_eq!([0, 999, 1000, 41_666, 1_234_567].map(count), ["0", "999", "1,000", "41,666", "1,234,567"]);
}

#[test]
fn the_last_question_and_the_whole_chat() {
    let mut u = Usage::default();
    for s in [spent(1000, 20, Some(0.0007)), spent(2000, 30, Some(0.0012))] {
        let mut last = Sum::default();
        last.add(&s);
        u.last = Some(last);
        u.all.add(&s);
    }
    assert_eq!(rows(&u), [["Input tokens", "2,000", "3,000"], ["Output tokens", "30", "50"], ["Cost", "$0.0012", "$0.0019"]].map(|r| r.map(String::from)));
    // One without a price: said so, never a guess.
    u.all.add(&spent(10, 10, None));
    assert_eq!(rows(&u)[2][2], "$0.0019 or more");
    // A step that was sent and broke off: more may have been paid.
    let mut broke = Sum::default();
    broke.add(&Spent { unknown: true, ..spent(10, 10, Some(0.0019)) });
    assert_eq!(broke.cost_words(), "$0.0019 or more");
    let mut none = Sum::default();
    none.add(&spent(120, 30, None));
    assert_eq!(none.cost_words(), "Not known");
    assert_eq!(Sum::default().cost_words(), "Free");
}
