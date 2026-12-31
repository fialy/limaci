//! A picture's resize handles: over the picture and inside it, in the
//! middle of its part on screen, small on a small picture, and seen on any
//! colour. "The handle is sometimes not visible": it lay behind the
//! picture, half outside it, and off screen on a tall one.

use crate::editor::{Editor, image};
use gpui::{Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use learning_skills_core::{Block, BlockId, BlockKind, Document, RichText};

const PIC: BlockId = BlockId(2);

fn png(w: u32, h: u32, colour: [u8; 3]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let [r, g, b] = colour;
    ::image::RgbaImage::from_pixel(w, h, ::image::Rgba([r, g, b, 255])).write_to(&mut out, ::image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn text(id: u64) -> Block {
    let mut b = Block::new(BlockId(id), BlockKind::Text);
    b.text = RichText::plain(format!("SYNC TEST {id}"));
    b
}

/// Text 1, a picture `w` × `h` (2), then text 3 to 40.
fn doc(w: u32, h: u32, colour: [u8; 3]) -> Document {
    let src = image::store_image(&png(w, h, colour), "png", Some("handle")).unwrap();
    let pic = Block::new(PIC, BlockKind::Image { src, alt: None, width: None });
    Document { blocks: [text(1), pic].into_iter().chain((3..=40).map(text)).collect(), ..Document::default() }
}

/// In a window 700 × 500.
fn open<'a>(cx: &'a mut TestAppContext, name: &str, w: u32, h: u32) -> (crate::persistence::TestDir, Entity<Editor>, &'a mut VisualTestContext) {
    let dir = crate::persistence::TestDir::new(name);
    let doc = doc(w, h, [200, 30, 30]);
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, doc));
    cx.simulate_resize(size(px(700.), px(500.)));
    cx.run_until_parked();
    (dir, ed, cx)
}

fn frame(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("picture-frame-2").expect("the picture was drawn")
}

fn handles(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 2] {
    ["picture-handle-left-2", "picture-handle-right-2"].map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn")))
}

fn grabs(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 2] {
    ["picture-grab-left-2", "picture-grab-right-2"].map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn")))
}

fn inside(b: Bounds<Pixels>, of: Bounds<Pixels>) -> bool {
    b.left() >= of.left() && b.right() <= of.right() && b.top() >= of.top() && b.bottom() <= of.bottom()
}

fn width(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<f32> {
    ed.read_with(cx, |ed, _| match &ed.core.doc.blocks.iter().find(|b| b.id == PIC).unwrap().kind {
        BlockKind::Image { width, .. } => *width,
        _ => None,
    })
}

fn place(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    ed.read_with(cx, |ed, _| ed.core.doc.blocks.iter().position(|b| b.id == PIC).unwrap())
}

fn press(cx: &mut VisualTestContext, p: Point<Pixels>, clicks: usize) {
    cx.simulate_event(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: None });
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::none(), click_count: clicks, first_mouse: false });
    cx.run_until_parked();
}

fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    press(cx, from, 1);
    for i in 1..=4 {
        let at = from + (to - from) * (i as f32 / 4.);
        cx.simulate_event(MouseMoveEvent { position: at, modifiers: Modifiers::none(), pressed_button: Some(MouseButton::Left) });
        cx.run_until_parked();
    }
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: to, modifiers: Modifiers::none(), click_count: 1 });
    cx.run_until_parked();
}

/// Ordinary, tiny, narrow and flat: the handle and what grabs it are
/// inside the picture, at most half as high, and leave its middle free.
#[gpui::test]
fn the_handles_are_inside_any_picture(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    for (w, h) in [(300, 120), (16, 16), (24, 200), (400, 10), (60, 60)] {
        let (_dir, _ed, cx) = open(cx, &format!("handle-inside-{w}-{h}"), w, h);
        let f = frame(cx);
        for b in handles(cx) {
            assert!(inside(b, f), "{w}x{h}: {b:?} in {f:?}");
            assert!(b.size.height <= f.size.height / 2. + px(0.5), "{w}x{h}: {b:?} is too high for {f:?}");
        }
        let [l, r] = grabs(cx);
        assert!(inside(l, f) && inside(r, f), "{w}x{h}: {l:?} {r:?} in {f:?}");
        assert!(l.size.width <= px(16.) && r.left() - l.right() >= f.size.width / 3. - px(0.5), "{w}x{h}: the middle is the picture's own");
    }
}

/// A tall picture, scrolled partly away at the top and at the bottom: the
/// handles are on screen in every frame, in the middle of what shows.
#[gpui::test]
fn on_a_tall_picture_the_handles_stay_on_screen(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ed, cx) = open(cx, "handle-tall", 400, 1600);
    let view = ed.read_with(cx, |ed, _| ed.list.viewport_bounds());
    let (mut cut_top, mut cut_bottom) = (0, 0);
    for step in 0..30 {
        let Some(f) = cx.debug_bounds("picture-frame-2") else { break };
        let seen = f.intersect(&view);
        if seen.size.height < px(20.) {
            break;
        }
        cut_top += (f.top() < view.top()) as usize;
        cut_bottom += (f.bottom() > view.bottom()) as usize;
        for b in handles(cx) {
            assert!(inside(b, seen), "step {step}: {b:?} in {seen:?}");
            assert!((b.center().y - seen.center().y).abs() <= px(1.), "step {step}: {b:?} in the middle of {seen:?}");
        }
        cx.simulate_event(gpui::ScrollEvent { position: view.center(), delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-60.))), ..Default::default() });
        cx.run_until_parked();
    }
    assert!(cut_top > 3 && cut_bottom > 3, "cut at the top {cut_top} times, at the bottom {cut_bottom}");
}

/// The whole grab area resizes, also beside the pill, and nothing moves:
/// the press is the handle's alone, not the picture's drag nor the
/// editor's. A double click there goes back to the natural size.
#[gpui::test]
fn the_grab_area_resizes_and_a_double_click_resets(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ed, cx) = open(cx, "handle-grab", 300, 120);
    let [_, r] = grabs(cx);
    for from in [point(r.left() + px(1.), r.center().y), point(r.center().x, r.top() + px(1.))] {
        let was = frame(cx).size.width;
        press(cx, from, 1);
        alone(&ed, cx);
        // Also downwards, where a drag of the picture would move it.
        let to = from + point(px(-20.), px(150.));
        for i in 1..=4 {
            move_to(cx, from + (to - from) * (i as f32 / 4.), true);
            assert!(!cx.update(|_, cx| cx.has_active_drag()), "nothing is dragged");
        }
        release(cx, to, 1);
        assert_eq!(width(&ed, cx), Some(f32::from(was) - 40.));
        assert_eq!(place(&ed, cx), 1, "the picture stays where it is");
        let [_, r] = grabs(cx);
        for clicks in [1, 2] {
            press(cx, r.center(), clicks);
            alone(&ed, cx);
            release(cx, r.center(), clicks);
        }
        assert_eq!(width(&ed, cx), None, "its natural size again");
        assert!(ed.read_with(cx, |ed, _| ed.resize.is_none()), "no resize goes on");
        move_to(cx, r.center() - point(px(30.), px(0.)), false);
        assert_eq!((width(&ed, cx), frame(cx).size.width), (None, was), "nor starts again as the pointer moves");
    }
}

/// The press went to the handle only: no drag of the picture waits for the
/// pointer to move, and the editor selects nothing.
fn alone(ed: &Entity<Editor>, cx: &mut VisualTestContext) {
    assert!(ed.read_with(cx, |ed, _| ed.picture_press.is_none()), "not the picture's press");
    assert!(ed.read_with(cx, |ed, _| ed.drag.is_none()), "not the editor's press");
}

fn move_to(cx: &mut VisualTestContext, p: Point<Pixels>, held: bool) {
    cx.simulate_event(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: held.then_some(MouseButton::Left) });
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, p: Point<Pixels>, clicks: usize) {
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::none(), click_count: clicks });
    cx.run_until_parked();
}

/// Also a small picture can still be moved by its body.
#[gpui::test]
fn a_small_pictures_body_still_drags_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ed, cx) = open(cx, "handle-body", 30, 30);
    let from = frame(cx).center();
    let row = cx.debug_bounds("editor-row-5").expect("row 5");
    drag(cx, from, point(row.center().x, row.top() + px(3.)));
    assert_eq!((place(&ed, cx), width(&ed, cx)), (3, None), "moved, not resized");
}

#[gpui::test]
fn a_read_only_note_has_no_handles(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ed, cx) = open(cx, "handle-read-only", 300, 120);
    ed.update(cx, |ed, cx| {
        ed.read_only = true;
        cx.notify();
    });
    cx.run_until_parked();
    frame(cx);
    assert!(cx.debug_bounds("picture-handle-left-2").is_none() && cx.debug_bounds("picture-grab-right-2").is_none());
}

// ---- what is really painted ----

/// An editor alone on the page's colour, drawn off the screen.
#[cfg(target_os = "macos")]
struct Page(Entity<Editor>);

#[cfg(target_os = "macos")]
impl gpui::Render for Page {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        gpui::div().size_full().bg(crate::design::color::background()).child(self.0.clone())
    }
}

#[cfg(target_os = "macos")]
struct Drawn {
    cx: gpui::HeadlessAppContext,
    w: gpui::WindowHandle<Page>,
    ed: Entity<Editor>,
}

#[cfg(target_os = "macos")]
impl Drawn {
    /// `None` on a Mac that can't draw (some virtual ones).
    fn new(doc: Document, w: f32, h: f32) -> Option<Drawn> {
        use gpui::AppContext as _;
        use std::sync::Arc;
        if let Err(e) = gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new() {
            eprintln!("not checked, nothing draws here: {e}");
            return None;
        }
        let mut cx = gpui::HeadlessAppContext::with_platform(Arc::new(gpui_platform_apple::AppleTextSystem::new()), Arc::new(crate::design::icons::Assets), || {
            Ok(Some(Box::new(gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new()?)))
        });
        cx.update(|cx| {
            crate::editor::init(cx);
            crate::design::text_field::init(cx);
        });
        let ed = cx.update(|cx| cx.new(|cx| Editor::with_doc(cx, doc)));
        let page = ed.clone();
        let w = cx.open_window(size(px(w), px(h)), |_, cx| cx.new(|_| Page(page))).unwrap();
        let mut d = Drawn { cx, w, ed };
        d.rest();
        Some(d)
    }

    /// Drawn again until pictures are decoded and faded in.
    fn rest(&mut self) {
        for _ in 0..15 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.cx.advance_clock(std::time::Duration::from_millis(50));
            self.cx.update(|cx| cx.refresh_windows());
            self.cx.run_until_parked();
        }
    }

    fn frame(&mut self, id: BlockId) -> Bounds<Pixels> {
        let ed = self.ed.clone();
        self.cx.update(|cx| *ed.read(cx).images.boxes.borrow().get(&id).expect("the picture was drawn"))
    }

    fn hover(&mut self, p: Point<Pixels>) {
        self.w
            .update(&mut self.cx, |_, window, cx| {
                window.dispatch_event(gpui::PlatformInput::MouseMove(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: None }), cx);
            })
            .unwrap();
        self.cx.update(|cx| cx.refresh_windows());
        self.cx.run_until_parked();
    }

    fn picture(&mut self) -> ::image::RgbaImage {
        self.cx.capture_screenshot(self.w.into()).unwrap();
        self.cx.capture_screenshot(self.w.into()).unwrap()
    }
}

/// Hovered, a handle is seen whole on a white, a black and a page-coloured
/// picture, in light and dark: inside the picture's edge there are dots
/// far from its colour, over most of the pill's width.
#[cfg(target_os = "macos")]
#[test]
fn a_hovered_handle_is_seen_on_any_picture() {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("handle-pixels");
    let was = crate::theme::dark();
    for dark in [false, true] {
        crate::theme::set_dark(dark);
        let page = gpui::Rgba::from(crate::design::color::background());
        let page = [page.r, page.g, page.b].map(|v| (v * 255.).round() as u8);
        for colour in [[255; 3], [0; 3], [128; 3], page] {
            let Some(mut d) = Drawn::new(doc(300, 120, colour), 700., 400.) else { return };
            let f = d.frame(PIC);
            d.hover(f.center());
            let image = d.picture();
            let k = image.width() as f32 / 700.;
            let y = (f32::from(f.center().y) * k) as u32;
            for (side, from, to) in [("left", f.left(), f.left() + px(16.)), ("right", f.right() - px(16.), f.right())] {
                let dots = (f32::from(from) * k) as u32..(f32::from(to) * k) as u32;
                let seen = dots.filter(|x| image.get_pixel(*x, y).0[..3].iter().zip(colour).any(|(a, b)| a.abs_diff(b) > 60)).count() as f32 / k;
                assert!(seen >= 2.5, "dark {dark}, the {side} handle on {colour:?}: only {seen}pt of it is seen");
            }
        }
    }
    crate::theme::set_dark(was);
}

/// Pictures to look at: `LSA_PICTURES` says where they go, `LSA_WHAT` what
/// they're called ("before", "after"). Made-up notes only.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "draws pictures: LSA_PICTURES=<folder>"]
fn code_and_handle_pictures() {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("handle-pictures");
    let to = std::path::PathBuf::from(std::env::var_os("LSA_PICTURES").expect("LSA_PICTURES"));
    let what = std::env::var("LSA_WHAT").unwrap_or_else(|_| "after".into());
    let was = crate::theme::dark();
    let code = |id: u64, lang: Option<&str>, words: &str| {
        let mut b = Block::new(BlockId(id), BlockKind::Code { lang: lang.map(str::to_string) });
        b.text = RichText::plain(words);
        b
    };
    let long = "let made_up_value = some_function(first_argument, second_argument, third_argument, fourth_argument, fifth_argument);";
    for dark in [false, true] {
        crate::theme::set_dark(dark);
        let look = if dark { "dark" } else { "light" };
        let page = gpui::Rgba::from(crate::design::color::background());
        let page = [page.r, page.g, page.b].map(|v| (v * 255.).round() as u8);
        let save = |d: &mut Drawn, name: &str| d.picture().save(to.join(format!("{what}-{look}-{name}.png"))).unwrap();
        // The bar shows on the block under the pointer.
        let blocks = || vec![text(1), code(10, Some("rust"), long), code(11, None, &format!("let a = 1;\nlet b = 2;\n{long}")), code(12, None, ""), code(13, Some("python"), "x = 1"), text(3)];
        for (window, w) in [("wide", 700.), ("narrow", 340.)] {
            for (name, id) in [("one-line", 10), ("three-lines", 11), ("empty", 12), ("short", 13)] {
                let Some(mut d) = Drawn::new(Document { blocks: blocks(), ..Document::default() }, w, 420.) else { return };
                let ed = d.ed.clone();
                let at = d.cx.update(|cx| ed.read(cx).text_cache.borrow().get(&BlockId(id)).unwrap().bounds);
                d.hover(point(px(w / 2.), at.center().y));
                save(&mut d, &format!("code-{window}-{name}"));
            }
        }
        for (name, w, h, colour) in [
            ("white", 300, 160, [255; 3]),
            ("black", 300, 160, [0; 3]),
            ("page", 300, 160, page),
            ("grey", 300, 160, [128; 3]),
            ("tiny", 24, 24, [40, 90, 160]),
            ("flat", 400, 10, [40, 90, 160]),
        ] {
            let Some(mut d) = Drawn::new(doc(w, h, colour), 700., 360.) else { return };
            let at = d.frame(PIC).center();
            d.hover(at);
            save(&mut d, &format!("handle-{name}"));
        }
        for (name, by) in [("tall-top", 0.), ("tall-middle", 700.), ("tall-end", 1400.)] {
            let Some(mut d) = Drawn::new(doc(400, 1600, [40, 90, 160]), 700., 360.) else { return };
            let ed = d.ed.clone();
            d.cx.update(|cx| ed.update(cx, |ed, cx| { ed.list.scroll_by(px(by)); cx.notify() }));
            d.rest();
            let f = d.frame(PIC);
            d.hover(point(f.center().x, f.top().max(px(0.)) + px(40.)));
            save(&mut d, &format!("handle-{name}"));
        }
    }
    crate::theme::set_dark(was);
}

/// Pictures of code blocks' tools and long lines, as the ones above.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "draws pictures: LSA_PICTURES=<folder>"]
fn code_tools_pictures() {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("code-pictures");
    let to = std::path::PathBuf::from(std::env::var_os("LSA_PICTURES").expect("LSA_PICTURES"));
    let what = std::env::var("LSA_WHAT").unwrap_or_else(|_| "after".into());
    let was = crate::theme::dark();
    let long = "let made_up_value = some_function(first_argument, second_argument, third_argument, fourth_argument, fifth_argument, (3, 100));";
    let three = format!("{long}\nlet b = 2;\nlet c = 3;");
    let three = three.as_str();
    for dark in [false, true] {
        crate::theme::set_dark(dark);
        let look = if dark { "dark" } else { "light" };
        for (name, lang, words, w, part) in [
            ("rest", Some("rust"), three, 700., 0.),
            ("half", Some("rust"), three, 700., 0.5),
            ("end", Some("rust"), three, 700., 1.),
            ("one-line", Some("rust"), "let a = 1;", 700., 0.),
            ("no-language", None, three, 700., 0.),
            ("narrow", Some("rust"), three, 340., 0.),
            ("narrow-end", Some("rust"), three, 340., 1.),
        ] {
            let mut b = Block::new(BlockId(10), BlockKind::Code { lang: lang.map(str::to_string) });
            b.text = RichText::plain(words);
            let Some(mut d) = Drawn::new(Document { blocks: vec![text(1), b, text(3)], ..Document::default() }, w, 260.) else { return };
            let ed = d.ed.clone();
            let at = d.cx.update(|cx| ed.read(cx).text_cache.borrow().get(&BlockId(10)).unwrap().bounds);
            d.hover(point(px(w / 2.), at.center().y));
            let scroll = d.cx.update(|cx| ed.read(cx).tables.scroll_handle(BlockId(10)));
            scroll.set_offset(point(-scroll.max_offset().x * part, px(0.)));
            d.rest();
            d.picture().save(to.join(format!("{what}-{look}-tools-{name}.png"))).unwrap();
        }
    }
    crate::theme::set_dark(was);
}
