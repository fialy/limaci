//! The words of a quote, and of a selection told again. How it's drawn,
//! and what's sent: `ask_about_tests`.

use super::{CUT, END, MAX, Part, with_parts, words};

#[test]
fn a_selection_reads_sensibly_shortened() {
    assert_eq!(words("the water"), "the water");
    // Line breaks stay, without the empty lines and the common room.
    assert_eq!(words("  one\n\n    two\t\n\n  three\n"), "one\n  two\nthree");
    assert_eq!(words("- Weigh the flour\n    - Cold water\n- Salt last"), "- Weigh the flour\n    - Cold water\n- Salt last");
    // Code keeps its steps in, and a formula its signs, bars too.
    assert_eq!(words("\tfn f() {\n\t\tg(|x| x - 1)\n\t}"), "fn f() {\n    g(|x| x - 1)\n}");
    assert_eq!(words("22\u{00B2} = 484 and |x| - |y|"), "22\u{00B2} = 484 and |x| - |y|");
    assert_eq!(words("|a - b|\n|c|"), "|a - b|\n|c|");
    // A table without its lines.
    assert_eq!(words("| a | b |\n| --- | :-: |\n| 1 | 2 |"), "a \u{00B7} b\n1 \u{00B7} 2");
}

#[test]
fn a_long_one_is_cut_on_a_letter() {
    let long = "\u{4F60}\u{597D}\u{1F642} ".repeat(MAX);
    let cut = words(&long);
    assert_eq!(cut.chars().count(), MAX + 1);
    assert!(cut.ends_with('\u{2026}') && long.starts_with(cut.trim_end_matches('\u{2026}')));
}

#[test]
fn a_message_told_again_has_its_selections_in_the_room_there_is() {
    let part = |title: &str, text: &str| Part { title: title.into(), text: text.into() };
    let saved = "About: A (selection)\nWhy?";
    let a = "\n\n(The text I had selected in \u{201C}A\u{201D}:)\n\n";
    let whole = with_parts(saved, &[part("A", "one\n\ntwo"), part("B", "three")], 1000);
    assert_eq!(whole, format!("{saved}{a}one\n\ntwo{END}{}three{END}", a.replace('A', "B")));
    // Too long: cut on a letter, said, and never over the room.
    let long = part("A", &"\u{1F642}".repeat(500));
    for room in 0..400 {
        let out = with_parts(saved, &[long.clone(), part("B", "three")], room);
        assert!(out == saved || (out.starts_with(&format!("{saved}{a}\u{1F642}")) && out.ends_with(CUT)), "{room}: {out}");
        assert!(out == saved || out.chars().count() <= room, "{room}");
    }
    assert!(with_parts(saved, &[long], 399).ends_with(CUT));
}
