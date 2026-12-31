//! How the snail moves: numbers only.

use super::*;

const WIDE: f64 = 320.;

fn quiet() -> Around {
    Around { width: WIDE, left: MARGIN, well: true, ..Default::default() }
}

fn ai(act: Act) -> Around {
    Around { ai: Some(act), ..quiet() }
}

/// Drawn 60 times a second from `from` to `to`; how it stood at each.
fn run(s: &mut Snail, a: Around, from: f64, to: f64) -> Vec<Pose> {
    let n = ((to - from) * 60.).round() as usize;
    (0..=n)
        .map(|i| from + i as f64 / 60.)
        .map(|t| {
            s.update(t, a, Arrival::Peek);
            s.pose(t)
        })
        .collect()
}

/// Arrived, and standing still.
fn standing() -> Snail {
    let mut s = Snail::new();
    run(&mut s, quiet(), 0., 7.);
    assert_eq!((s.doing, s.pose(7.).x, s.pose(7.).y), (Doing::Idle, HOME, 0.));
    s
}

/// No part goes further from one frame to the next than its fastest move
/// does. A snail that's hidden may be anywhere.
fn glides(poses: &[Pose], what: &str) {
    for (i, w) in poses.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        if a.y >= HIDDEN - 0.5 || b.y >= HIDDEN - 0.5 {
            continue;
        }
        for (name, x, y, most) in [
            ("x", a.x, b.x, 6.),
            ("y", a.y, b.y, 16.),
            ("shell", a.shell, b.shell, 25.),
            ("body", a.body, b.body, 0.2),
            ("stalks", a.stalks, b.stalks, 0.25),
            ("look x", a.look.0, b.look.0, 0.6),
            ("look y", a.look.1, b.look.1, 0.6),
            ("wide", a.squash.1, b.squash.1, 0.05),
            ("smile", a.smile, b.smile, 0.35),
        ] {
            assert!((x - y).abs() <= most, "{what}: {name} jumps from {x} to {y}, frame {i}");
        }
    }
}

#[test]
fn a_part_goes_on_from_where_it_is() {
    let mut p = Part::new(0.);
    p.go(0., 1., 10., even);
    p.go(0.5, 1., 0., even);
    assert!((p.at(0.5) - 5.).abs() < 1e-9);
    assert!((p.at(0.501) - 5.).abs() < 0.05, "no jump where the second begins");
    assert_eq!((p.at(1.5), p.goal()), (0., 0.));
    p.tidy(2.);
    assert!(p.moves.is_empty() && p.at(2.) == 0. && !p.busy(2.));
}

/// Each arrival ends with the snail standing on the edge, eyes open, and
/// everything put away.
#[test]
fn every_arrival_ends_standing() {
    for (how, x) in ARRIVALS.into_iter().zip([110., 170., 140., 110., 150.]) {
        let mut s = Snail::new();
        let mut poses = vec![];
        for i in 0..=60 * 10 {
            let t = f64::from(i) / 60.;
            s.update(t, quiet(), how);
            poses.push(s.pose(t));
        }
        // (The fall is as fast as it's meant to be.)
        if how != Arrival::Roll {
            glides(&poses, how.name());
        }
        let p = s.pose(10.);
        assert_eq!((s.doing, p.y, p.body, p.stalks, p.smile, p.seen), (Doing::Idle, 0., 1., 1., 0., 1.), "{how:?}");
        assert!((p.x - x).abs() < 0.01, "{how:?} at {}", p.x);
        assert!((p.shell / 360.).fract().abs() < 1e-9 && p.squash == (0., 1., 1.) && p.look == (0., 0.), "{how:?}: {p:?}");
        for put_away in [P::Leaf, P::Trail] {
            assert!(s.at(put_away, 10.) < 0.01, "{how:?}: {put_away:?}");
        }
    }
}

/// Peek, by the page's numbers.
#[test]
fn peek_looks_over_the_edge_first() {
    let mut s = Snail::new();
    s.update(0., quiet(), Arrival::Peek);
    assert_eq!(s.pose(0.3).y, HIDDEN);
    assert_eq!(s.pose(1.).y, 31.);
    assert!((s.pose(1.5).look.0 + 1.1).abs() < 1e-9 && (s.pose(2.).look.0 - 1.1).abs() < 1e-9);
    assert_eq!(s.pose(3.4).y, 0.);
    assert!(s.open(2.64) < 0.1 && s.open(2.8) == 1.);
}

/// From any state into any other, at any moment: it never jumps.
#[test]
fn nothing_jumps_between_states() {
    let all = [
        ("idle", quiet()),
        ("typing", Around { keys: 1, caret: Some(0.9), ..quiet() }),
        ("thinking", ai(Act::Thinking)),
        ("reading", ai(Act::Reading)),
        ("writing", Around { words: 9, ..ai(Act::Writing) }),
        ("taken", Around { taken: true, ..quiet() }),
        ("a row", Around { left: 190., ..quiet() }),
    ];
    for (a_name, a) in all {
        for (b_name, b) in all {
            for after in [0.13, 0.45, 1.2, 4.7] {
                let mut s = standing();
                let mut poses = run(&mut s, a, 7.1, 7.1 + after);
                poses.extend(run(&mut s, b, 7.1 + after + 1. / 60., 11. + after));
                poses.extend(run(&mut s, a, 11. + after + 1. / 60., 13. + after));
                glides(&poses, &format!("{a_name} for {after} s, then {b_name}"));
            }
        }
    }
}

/// A key or a turn in the middle of an arrival.
#[test]
fn an_arrival_can_be_left_at_any_moment() {
    for how in ARRIVALS {
        for tenth in 0..80 {
            let after = f64::from(tenth) / 10. + 0.05;
            // (Falling: as fast as it's meant to be.)
            if how == Arrival::Roll && after < 1.4 {
                continue;
            }
            let mut s = Snail::new();
            s.update(0., quiet(), how);
            let mut poses = run(&mut s, quiet(), 1. / 60., after);
            let from = poses.len() - 1;
            poses.extend(run(&mut s, ai(Act::Thinking), after + 1. / 60., after + 2.5));
            glides(&poses[from..], &format!("{how:?} left after {after}"));
            assert!(s.at(P::Leaf, after + 2.5) < 0.01, "{how:?} left after {after}");
            let p = s.pose(after + 2.5);
            assert!(p.y.abs() < 0.01 && p.body == 1. && p.stalks > 0.99, "{how:?} left after {after}: {p:?}");
        }
    }
}

#[test]
fn a_typed_letter_is_looked_at_for_a_while() {
    let mut s = standing();
    let typed = |keys, caret| Around { keys, caret: Some(caret), ..quiet() };
    run(&mut s, typed(1, 0.), 8., 8.4);
    assert_eq!(s.pose(8.4).look, (-1.2, 1.1));
    run(&mut s, typed(2, 1.), 8.5, 9.);
    assert_eq!(s.pose(9.).look, (1.2, 1.1));
    run(&mut s, typed(2, 1.), 9.1, 9.8);
    assert_eq!(s.doing, Doing::Typing, "still, for a second and a half");
    run(&mut s, typed(2, 1.), 9.9, 10.6);
    assert_eq!((s.doing, s.pose(10.6).look), (Doing::Idle, (0., 0.)));
}

/// It thinks on while the steps change, and only its eyes follow the lines.
#[test]
fn a_step_that_stays_the_same_starts_nothing_again() {
    let mut s = standing();
    run(&mut s, ai(Act::Thinking), 8., 10.);
    let since = s.since;
    let turned = s.pose(10.).shell;
    assert!(turned > 1.);
    run(&mut s, Around { words: 5, ..ai(Act::Thinking) }, 10.1, 11.);
    assert!(s.since == since && s.pose(11.).shell > turned);
    // A state shorter than `HOLDS` is waited out.
    run(&mut s, ai(Act::Reading), 11.1, 11.2);
    s.update(11.25, ai(Act::Writing), Arrival::Peek);
    assert_eq!(s.doing, Doing::Ai(Act::Reading));
    assert_eq!(s.next(11.25), Next::Frame);
    run(&mut s, ai(Act::Writing), 11.3, 11.8);
    assert_eq!(s.doing, Doing::Ai(Act::Writing));
}

#[test]
fn it_walks_only_while_words_arrive_and_stops_at_the_end() {
    let mut s = standing();
    run(&mut s, ai(Act::Writing), 8., 10.);
    assert_eq!(s.pose(10.).x, HOME, "no words yet");
    s.update(10.1, Around { words: 10, ..ai(Act::Writing) }, Arrival::Peek);
    run(&mut s, Around { words: 10, ..ai(Act::Writing) }, 10.2, 13.);
    assert!((s.pose(13.).x - HOME - STRIDE).abs() < 0.01, "one step for one piece");
    // Words keep coming: up to the end, and there it stands.
    for i in 0..60 * 12 {
        s.update(13. + f64::from(i) / 60., Around { words: 11 + i as usize, ..ai(Act::Writing) }, Arrival::Peek);
    }
    assert!((s.pose(25.).x - right_end(WIDE)).abs() < 0.01);
    // Done: a smile, a hop, and it stays there.
    let done = Around { words: 900, ..quiet() };
    let poses = run(&mut s, done, 25., 26.);
    assert!(s.pose(26.).smile == 1. && poses.iter().any(|p| p.squash.0 < -2.), "smiles and hops");
    run(&mut s, done, 26.1, 28.);
    assert!(s.pose(28.).smile == 0. && s.pose(28.).x == right_end(WIDE));
    // The next turn: down, and up again further left.
    let poses = run(&mut s, ai(Act::Thinking), 28.1, 30.);
    assert!(poses.iter().any(|p| p.y >= HIDDEN) && s.pose(30.).x == HOME && s.pose(30.).y == 0.);
    glides(&poses, "back to the start");
}

#[test]
fn a_turn_that_failed_doesnt_smile() {
    let mut s = standing();
    run(&mut s, ai(Act::Thinking), 8., 9.);
    let poses = run(&mut s, Around { well: false, ..quiet() }, 9.1, 11.);
    assert!(poses.iter().all(|p| p.smile == 0.) && s.doing == Doing::Idle);
}

#[test]
fn it_hides_while_its_place_is_taken() {
    let mut s = standing();
    let taken = Around { taken: true, ..ai(Act::Thinking) };
    s.update(8., taken, Arrival::Peek);
    assert!(!s.shown(), "the pill has its mark from now on");
    run(&mut s, taken, 8.02, 9.);
    assert_eq!((s.pose(9.).y, s.next(9.)), (HIDDEN, Next::Never));
    // Free for a moment only: it stays down.
    s.update(9.1, ai(Act::Thinking), Arrival::Peek);
    assert!(matches!(s.next(9.1), Next::At(t) if (t - 9.1 - HOLDS).abs() < 1e-6), "{:?}", s.next(9.1));
    s.update(9.2, taken, Arrival::Peek);
    run(&mut s, ai(Act::Thinking), 9.3, 10.4);
    assert!(s.shown() && s.pose(10.4).y == 0. && s.doing == Doing::Ai(Act::Thinking));
}

/// Right of a row's words, never through them; hidden without the room.
#[test]
fn it_makes_way_for_the_rows_words() {
    let mut s = standing();
    let row = Around { left: 200., ..ai(Act::Reading) };
    let poses = run(&mut s, row, 8., 10.);
    assert!(poses.iter().all(|p| p.y > 30. || p.x == HOME || p.x == 200. + SPARE), "down, across, up");
    assert_eq!((s.pose(10.).x, s.pose(10.).y), (200. + SPARE, 0.));
    // The number in its words grows: no reason to move.
    let poses = run(&mut s, Around { left: 203., ..row }, 10., 11.);
    assert!(poses.iter().all(|p| (p.x, p.y) == (200. + SPARE, 0.)), "it stays");
    for i in 0..60 * 6 {
        s.update(11. + f64::from(i) / 60., Around { words: i as usize, left: 200., ..ai(Act::Writing) }, Arrival::Peek);
    }
    assert!((s.pose(17.).x - right_end(WIDE)).abs() < 0.01);
    run(&mut s, Around { left: 200., ..quiet() }, 17., 19.);
    run(&mut s, row, 19.1, 21.);
    assert_eq!(s.pose(21.).x, 200. + SPARE, "a new turn: the first free place");
    run(&mut s, Around { left: 260., ..quiet() }, 21.1, 22.);
    assert!(!s.shown() && s.pose(22.).y == HIDDEN);
    // The panel opens with the row there.
    let mut s = Snail::new();
    s.update(0., Around { left: 200., ..quiet() }, Arrival::Walk);
    assert!((0..70).all(|i| s.pose(f64::from(i) / 10.).x == 200. + SPARE));
}

/// Left alone it goes in, and then nothing is drawn any more.
#[test]
fn it_rests_and_a_key_wakes_it() {
    let mut s = standing();
    run(&mut s, quiet(), 7.1, 29.);
    let p = s.pose(29.);
    assert_eq!((s.doing, p.body, p.stalks, p.y), (Doing::Resting, IN, STALKS_IN, SITS));
    assert_eq!(s.next(29.), Next::Never);
    let typed = Around { keys: 9, caret: Some(0.5), ..quiet() };
    let poses = run(&mut s, typed, 60., 61.5);
    glides(&poses, "waking");
    assert!(s.pose(61.).body == 1. && s.pose(61.).stalks == 1. && s.pose(61.).y == 0.);
}

/// A row under it in the middle of an arrival: nothing of that is left
/// behind.
#[test]
fn an_arrival_left_halfway_is_put_away() {
    let row = Around { left: 200., ..quiet() };
    for how in ARRIVALS {
        for tenth in 0..80 {
            let after = f64::from(tenth) / 10. + 0.05;
            let mut s = Snail::new();
            s.update(0., quiet(), how);
            run(&mut s, quiet(), 1. / 60., after);
            run(&mut s, row, after + 1. / 60., after + 4.);
            let (t, what) = (after + 4., format!("{how:?} after {after}"));
            for p in [P::Leaf, P::Trail] {
                assert!(s.at(p, t) < 0.01, "{what}: {p:?}");
            }
            let p = s.pose(t);
            assert!(p.seen == 1. && p.smile == 0. && (p.shell / 360.).fract().abs() < 1e-9 && p.x >= row.left, "{what}: {p:?}");
            assert_eq!((p.y, p.body), (0., 1.), "{what}");
        }
    }
}

/// While it only turns its shell and looks about, half the frames will do;
/// all of them for stretching up to read, a blink and a step.
#[test]
fn at_work_it_asks_for_fewer_frames() {
    // (It stands already, so thinking is only its shell and its eyes.)
    for (act, first) in [(Act::Thinking, Next::Slow), (Act::Reading, Next::Frame)] {
        let mut s = standing();
        run(&mut s, ai(act), 8., 8.2);
        assert_eq!(s.next(8.2), first, "{act:?}: getting there");
        run(&mut s, ai(act), 8.21, 8.9);
        assert_eq!(s.next(8.9), Next::Slow, "{act:?}");
    }
    let mut s = standing();
    run(&mut s, ai(Act::Thinking), 8., 9.62);
    assert_eq!(s.next(9.65), Next::Frame, "a blink");
    let mut s = standing();
    run(&mut s, ai(Act::Writing), 8., 9.);
    run(&mut s, Around { words: 9, ..ai(Act::Writing) }, 9.1, 9.4);
    assert_eq!(s.next(9.4), Next::Frame, "a step");
}

/// Between two blinks nothing is asked for but one timer.
#[test]
fn standing_still_asks_for_no_frames() {
    let mut s = standing();
    let Next::At(blink) = s.next(7.) else { panic!("{:?}", s.next(7.)) };
    assert!(blink > 7.5);
    s.update(blink, quiet(), Arrival::Peek);
    assert_eq!(s.next(blink), Next::Frame);
    s.update(blink + 0.3, quiet(), Arrival::Peek);
    assert!(matches!(s.next(blink + 0.3), Next::At(t) if (6. ..9.1).contains(&(t - blink))));
}

#[test]
fn reduce_motion_has_whole_poses() {
    let mut s = Snail::new();
    assert_eq!(s.still(0., quiet()), (Some(Still::Ahead), Next::At(20.)));
    assert_eq!(s.still(1., ai(Act::Reading)).0, Some(Still::Up));
    assert_eq!(s.still(2., ai(Act::Writing)).0, Some(Still::Ahead));
    assert_eq!(s.still(3., quiet()), (Some(Still::Smile), Next::At(5.4)));
    assert_eq!(s.still(5.5, quiet()), (Some(Still::Ahead), Next::At(23.)));
    assert_eq!(s.still(23., quiet()), (Some(Still::Shell), Next::Never));
    assert_eq!(s.still(24., Around { taken: true, ..quiet() }).0, None);
    assert_eq!(s.still(25., Around { left: right_end(WIDE) + 1., ..quiet() }).0, None, "no room beside a row's words");
    assert!(!s.shown());
}
