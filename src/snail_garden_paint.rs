//! Paints the shapes of `snail_garden` with GPUI.

use crate::snail_garden::{Ink, P, Paint, Shape, light_pixels};
use gpui::*;
use std::cell::RefCell;
use std::sync::Arc;

fn color(i: Ink) -> Hsla {
    Hsla::from(rgb(i.0)).opacity(i.1 as f32)
}

/// GPUI's fade goes across the painted shape's own box, and it bends the angle
/// when the box isn't square (`background_color` in its shaders). This gives the
/// angle and the two places that put the colours on the two points asked for.
/// `b`: the shape's box, left, top, right, bottom, in the points' own units.
fn background(p: Paint, b: [f64; 4]) -> Background {
    let ((from, a), (to, z)) = match p {
        Paint::Flat(i) => return color(i).into(),
        Paint::Fade(a, z) => (a, z),
    };
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let long = (to.0 - from.0).hypot(to.1 - from.1);
    let u = ((to.0 - from.0) / long, (to.1 - from.1) / long);
    let extent = if u.0.abs() > u.1.abs() { w } else { h };
    let place = |p: P| (((p.0 - (b[0] + b[2]) / 2.) * u.0 + (p.1 - (b[1] + b[3]) / 2.) * u.1) / extent + 0.5) as f32;
    let d = if w > h { (u.0, u.1 * w / h) } else { (u.0 * h / w, u.1) };
    let angle = (d.1.atan2(d.0).to_degrees() + 90.).rem_euclid(360.);
    linear_gradient(angle as f32, linear_color_stop(color(a), place(from)), linear_color_stop(color(z), place(to)))
}

type Stops = &'static [(f64, f64)];
thread_local! {
    /// The soft lights as pictures: at most three (the shell's, and the moon's by night and by day).
    static LIGHTS: RefCell<Vec<(u32, Stops, Arc<RenderImage>)>> = const { RefCell::new(Vec::new()) };
}

fn light(c: u32, stops: Stops) -> Arc<RenderImage> {
    LIGHTS.with_borrow_mut(|all| {
        if let Some(l) = all.iter().find(|l| l.0 == c && l.1 == stops) {
            return l.2.clone();
        }
        const N: u32 = 256;
        let mut pixels = light_pixels(c, stops, N as usize);
        // GPUI's pictures are blue first.
        pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let picture = image::RgbaImage::from_raw(N, N, pixels).expect("4 bytes a pixel");
        let l = Arc::new(RenderImage::new(vec![image::Frame::new(picture)]));
        all.push((c, stops, l.clone()));
        l
    })
}

/// `k`: points of the window for one of the stage's. `page`: the window's top left. While the page leaves, the page's own `.opacity(…)` counts for these too.
pub fn paint(shapes: &[Shape], k: f64, page: Point<Pixels>, window: &mut Window) {
    let to = |p: P| page + point(px((p.0 * k) as f32), px((p.1 * k) as f32));
    let path = |mut b: PathBuilder, points: &[P], closed: bool, ink: Background, window: &mut Window| {
        b.add_polygon(&points.iter().map(|&p| to(p)).collect::<Vec<_>>(), closed);
        if let Ok(path) = b.build() { window.paint_path(path, ink); }
    };
    for s in shapes {
        match s {
            Shape::Fill(points, p) => {
                let b = points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]);
                path(PathBuilder::fill(), points, true, background(*p, b), window);
            }
            Shape::Line { points, closed, width, ink } => {
                let line = StrokeOptions { line_width: (width * k) as f32, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                path(PathBuilder::fill().with_style(PathStyle::Stroke(line)), points, *closed, color(*ink).into(), window);
            }
            Shape::Dot(c, r, ink) => {
                let b = Bounds::from_corners(to((c.0 - r, c.1 - r)), to((c.0 + r, c.1 + r)));
                window.paint_quad(fill(b, color(*ink)).corner_radii(px((r * k) as f32)));
            }
            Shape::Block([x, y, w, h], r, p) => {
                let b = Bounds::from_corners(to((*x, *y)), to((x + w, y + h)));
                window.paint_quad(fill(b, background(*p, [*x, *y, x + w, y + h])).corner_radii(px((r * k) as f32)));
            }
            Shape::Light(c, r, ink, stops) => {
                let b = Bounds::from_corners(to((c.0 - r, c.1 - r)), to((c.0 + r, c.1 + r)));
                let _ = window.paint_image(b, b, Corners::default(), light(*ink, stops), 0, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // (Not `super::*`: GPUI has a `test` of its own.)
    use super::{Ink, P, Paint, background};

    /// What GPUI's shader makes of a fade at `p` (0 the first colour, 1 the second).
    fn shader(angle: f64, places: (f64, f64), b: [f64; 4], p: P) -> f64 {
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let r = (angle - 90.).to_radians();
        let mut d = (r.cos(), r.sin());
        if w > h { d.1 *= h / w } else { d.0 *= w / h }
        let extent = if d.0.abs() > d.1.abs() { w } else { h };
        let t = ((p.0 - (b[0] + b[2]) / 2.) * d.0 + (p.1 - (b[1] + b[3]) / 2.) * d.1) / (d.0.hypot(d.1) * extent) + 0.5;
        ((t - places.0) / (places.1 - places.0)).clamp(0., 1.)
    }

    #[test]
    fn a_fade_has_its_colours_where_they_are_asked_for() {
        for (from, to, b) in [((60., 34.), (45., 88.), [10., 34., 94., 86.]), ((60., 34.), (45., 88.), [40., 20., 60., 86.]), ((0., 5.), (100., 5.), [0., 0., 100., 9.])] {
            let shown = format!("{:?}", background(Paint::Fade((from, Ink(0, 1.)), (to, Ink(0xffffff, 1.))), b));
            // "LinearGradient(angle, LinearColorStop { …, percentage: a }, … b })"
            let angle: f64 = shown.split(['(', ',']).nth(1).unwrap().trim().parse().unwrap();
            let at: Vec<f64> = shown.split("percentage: ").skip(1).map(|s| s.split(' ').next().unwrap().parse().unwrap()).collect();
            let mid = ((from.0 + to.0) / 2., (from.1 + to.1) / 2.);
            for (p, want) in [(from, 0.), (mid, 0.5), (to, 1.)] {
                assert!((shader(angle, (at[0], at[1]), b, p) - want).abs() < 1e-3, "{p:?} {shown}");
            }
        }
    }
}
