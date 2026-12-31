//! The room above each top-level note in the sidebar, and what has to know
//! of it: the rows drawn, a drop, a row brought into view.

use super::*;
// `gpui::*` has a `test` of its own.
use std::prelude::v1::test;

fn rows(depths: &[usize]) -> Vec<(DocId, usize, bool)> {
    depths.iter().enumerate().map(|(i, &d)| (DocId(i as u64 + 1), d, false)).collect()
}

#[test]
fn each_skill_after_the_first_stands_eight_lower() {
    let t = Tops::of(&rows(&[0, 1, 2, 0, 0]));
    let tops: Vec<f32> = (0..=5).map(|i| t.top(i)).collect();
    assert_eq!(tops, [0., PITCH, 2. * PITCH, 3. * PITCH + 8., 4. * PITCH + 16., 5. * PITCH + 16.]);
    assert_eq!(t.slots(), 6, "room for all of the last one");
}

/// However far it's scrolled, each row on screen is drawn once.
#[test]
fn every_row_is_drawn_once() {
    let all = rows(&[0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let t = Tops::of(&all);
    for from in 0..t.slots() {
        for to in from + 1..=t.slots() {
            let drawn: Vec<usize> = (from..to).flat_map(|s| t.in_slot(s, s == from)).collect();
            let (top, foot) = (from as f32 * PITCH, to as f32 * PITCH);
            let seen: Vec<usize> = (0..all.len()).filter(|&i| t.top(i) < foot && t.top(i) + PITCH > top).collect();
            assert_eq!(drawn, seen, "slots {from}..{to}");
        }
    }
}

#[test]
fn a_drop_reads_the_rows_without_the_gaps() {
    let t = Tops::of(&rows(&[0, 1, 0]));
    assert_eq!(t.even(10.), 10.);
    assert_eq!(t.even(PITCH + 5.), PITCH + 5.);
    assert_eq!(t.even(2. * PITCH + 4.), 2. * PITCH, "in the gap: the next row's top");
    assert_eq!(t.even(2. * PITCH + 8. + 5.), 2. * PITCH + 5.);
    assert_eq!(t.even(9. * PITCH), 9. * PITCH - 8., "past the end");
    // At the end of a skill, or before the next.
    assert_eq!(t.line(2, 1), 2. * PITCH - ROW_GAP / 2.);
    assert_eq!(t.line(2, 0), 2. * PITCH + 8. - ROW_GAP / 2.);
}
