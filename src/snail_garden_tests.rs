use super::*;

const NONE: Option<P> = None;

fn go(g: &mut Garden, from: f64, to: f64, pointer: Option<P>) -> Vec<Shape> {
    let mut last = Vec::new();
    for i in 0..=((to - from) * 60.).round() as usize { last = g.draw(1000., 660., from + i as f64 / 60., pointer, true, false); }
    last
}

#[test]
fn all_six_come_before_one_comes_again() {
    let mut g = Garden::new(5);
    let mut seen = Vec::new();
    let mut was = None;
    for i in 0..60 * 200 {
        g.draw(1000., 660., i as f64 / 60., NONE, true, false);
        if g.acting() != was { was = g.acting(); seen.extend(was); }
    }
    assert!(seen.len() >= 12, "{seen:?}");
    for six in seen.chunks_exact(6) { assert!(ACTS.iter().all(|a| six.contains(a)), "{six:?}"); }
}

#[test]
fn pointed_at_it_hides_then_peeks_then_goes_on() {
    let mut g = Garden::new(5);
    go(&mut g, 0., 2., NONE);
    go(&mut g, 2., 4., Some((500., 520.)));
    assert!(g.hidden > 0.99 && g.rate < 0.01);
    let clock = g.clock;
    go(&mut g, 4., 5.5, Some((500., 200.)));
    assert!((g.hidden - 0.28).abs() < 0.02, "peeks: {}", g.hidden);
    assert!(g.clock - clock < 0.05, "it stands still meanwhile");
    go(&mut g, 5.5, 9., NONE);
    assert!(g.hidden < 0.01 && g.rate > 0.99 && g.clock > clock + 1.);
}

#[test]
fn nothing_jumps() {
    // The snail's outline moves less than 9 points in a frame, through every act.
    let mut g = Garden::new(5);
    let body = |s: &[Shape]| s.iter().find_map(|s| match s { Shape::Line { points, closed: true, .. } if points.len() == 126 => Some(points.clone()), _ => None }).unwrap();
    let mut was = body(&go(&mut g, 0., 0., NONE));
    for i in 1..60 * 90 {
        let now = body(&g.draw(1000., 660., i as f64 / 60., NONE, false, false));
        let far = was.iter().zip(&now).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1)).fold(0., f64::max);
        assert!(far < 9., "{far} at {}", i as f64 / 60.);
        was = now;
    }
}

#[test]
fn still_is_the_same_picture_at_any_time() {
    let mut g = Garden::new(5);
    let a = format!("{:?}", g.draw(1000., 660., 0., NONE, true, true));
    assert_eq!(a, format!("{:?}", g.draw(1000., 660., 33., Some((500., 520.)), true, true)));
}

#[test]
fn every_number_is_a_number_at_any_window_size() {
    for (w, h) in [(300., 400.), (1000., 660.), (2700., 700.), (900., 1400.)] {
        let mut g = Garden::new(9);
        for i in 0..300 { assert!(!format!("{:?}", g.draw(w, h, i as f64 / 4., NONE, i % 2 == 0, false)).contains("NaN")); }
    }
}


/// While the page fades each shape is see-through, so where many lie on
/// each other they'd stay solid: the shell's light has at most three.
#[test]
fn the_shell_fades_with_the_page() {
    let snail = Snail::new();
    let inside = |ring: &[P], p: P| {
        let mut within = false;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 { within = !within; }
        }
        within
    };
    let (mut some, mut most) = (0, 0);
    for x in 0..60 {
        for y in 0..60 {
            let p = (8.013 + x as f64, 23.017 + y as f64);
            let layers = snail.shine.iter().filter(|r| inside(r, p)).count();
            some += layers.min(1);
            most = most.max(layers);
        }
    }
    assert!(some > 1500 && most <= 3, "{some} places, {most} layers");
}

/// The one in an empty chat: inside its box, but for its glow by night,
/// and its eyes open.
#[test]
fn the_still_one_fits_its_box() {
    for night in [false, true] {
        let shapes = still(night);
        let mut points = 0;
        for s in &shapes {
            let (p, by): (Vec<P>, f64) = match s {
                Shape::Fill(p, _) => (p.clone(), 0.),
                Shape::Line { points, width, .. } if !night => (points.clone(), width / 2.),
                Shape::Dot(c, r, _) => (vec![*c], *r),
                _ => continue,
            };
            points += p.len();
            for (x, y) in p {
                assert!(x - by >= 0. && x + by <= STILL.0 && y - by >= 0. && y + by <= STILL.1, "{night}: {x} {y} by {by}");
            }
        }
        assert!(points > 100);
        assert_eq!(shapes.len(), still(night).len(), "the same each time");
    }
}
