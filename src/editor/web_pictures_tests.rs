//! "Load pictures from the web" (Settings › Privacy): off, a note's web
//! picture isn't downloaded; it says where it is instead, and that one can
//! be loaded by itself until the app quits. No test asks a real website:
//! `PRETEND` answers.

use super::{Editor, image};
use gpui::{AppContext, Entity, IntoElement, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use std::cell::RefCell;
use std::rc::Rc;
use learning_skills_core::{Block, BlockId, BlockKind, Document};

const URL: &str = "https://example.invalid/web-pictures-test.png";

#[gpui::test]
fn with_web_pictures_off_a_web_picture_is_not_downloaded(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-off");
    image::set_web_pictures(false);
    let pic = Block::new(BlockId(1), BlockKind::Image { src: URL.into(), alt: None, width: None });
    let doc = Document { blocks: vec![pic], ..Document::default() };
    let cx = cx.add_empty_window();
    let editor = cx.update(|_, cx| cx.new(|cx| Editor::with_doc(cx, doc)));
    let e = editor.clone();
    cx.draw(point(px(0.), px(0.)), size(px(900.), px(700.)), move |_, _| e.clone().into_any_element());
    assert!(!image::fetching(URL), "no download was started");
    assert!(cx.debug_bounds("web-pictures-off").is_some(), "the picture says why it isn't shown");
}

type Asked = Rc<RefCell<Vec<String>>>;

/// Answers in place of the web, and notes each address asked for. An
/// address in `moved` is sent on to the one beside it.
fn pretend(moved: &'static [(&'static str, &'static str)]) -> Asked {
    let asked: Asked = Rc::default();
    let a = asked.clone();
    image::PRETEND.set(Some(Box::new(move |url| {
        a.borrow_mut().push(url.to_string());
        if let Some((_, to)) = moved.iter().find(|(from, _)| *from == url) {
            return Ok(image::Reply::SentOn(to.to_string()));
        }
        let mut png = std::io::Cursor::new(Vec::new());
        // Wide, so a smaller copy is made to draw it.
        ::image::RgbaImage::from_pixel(3000, 30, ::image::Rgba([1, 2, 3, 255])).write_to(&mut png, ::image::ImageFormat::Png).unwrap();
        png.set_position(0);
        Ok(image::Reply::Picture { content_type: "image/png".into(), length: None, body: Box::new(png) })
    })));
    asked
}

fn show<'a>(srcs: &[&str], cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let blocks = srcs.iter().zip(1..).map(|(s, i)| Block::new(BlockId(i), BlockKind::Image { src: s.to_string(), alt: None, width: None })).collect();
    let cx = cx.add_empty_window();
    let ed = cx.update(|_, cx| cx.new(|cx| Editor::with_doc(cx, Document { blocks, ..Document::default() })));
    draw(&ed, cx);
    (ed, cx)
}

fn draw(ed: &Entity<Editor>, cx: &mut VisualTestContext) {
    for _ in 0..3 {
        let e = ed.clone();
        cx.draw(point(px(0.), px(0.)), size(px(900.), px(900.)), move |_, _| e.clone().into_any_element());
        cx.run_until_parked();
    }
}

fn press(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is shown")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn sent_on(ed: &Entity<Editor>, url: &str, cx: &mut VisualTestContext) -> Option<String> {
    match ed.update(cx, |_, cx| image::web(url, cx)) {
        image::Web::Off(next) => next,
        _ => panic!("still not loaded"),
    }
}

/// Nobody chose anything: no website is asked, for a note's pictures or
/// their sizes.
#[gpui::test]
fn at_first_nothing_is_asked_of_a_website(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-first");
    let asked = pretend(&[]);
    let (ed, cx) = show(&["https://one.invalid/a.png", "http://two.invalid/b.svg"], cx);
    cx.update(|_, cx| super::picture_sizes::read_ahead(vec!["https://one.invalid/a.png".into()], cx));
    draw(&ed, cx);
    assert!(asked.borrow().is_empty(), "{asked:?}");
    assert!(cx.debug_bounds("web-pictures-off").is_some());
}

/// As the app starts with nothing chosen, it's off.
#[gpui::test]
fn the_app_starts_with_web_pictures_off(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-start");
    image::set_web_pictures(true);
    cx.update(crate::app::init);
    assert!(!image::web_pictures());
}

/// "Load This Picture": that one, once; nothing in the library or the note,
/// the others stay as they are, and it's gone with the app.
#[gpui::test]
fn one_picture_is_loaded_until_the_app_quits(cx: &mut TestAppContext) {
    let dir = crate::persistence::TestDir::new("web-pictures-once");
    let _ = &dir;
    let asked = pretend(&[]);
    let (one, two) = ("https://one.invalid/a.png", "https://one.invalid/b.png");
    let (ed, cx) = show(&[one, two], cx);
    let before = ed.read_with(cx, |ed, _| ed.core.doc.clone());
    press("load-picture-1", cx);
    draw(&ed, cx);
    assert_eq!(*asked.borrow(), [one]);
    let file = image::copy_of(one).expect("loaded");
    let assets = crate::persistence::assets_dir();
    // A smaller copy would be written by a thread of its own.
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!image::remote_dir().exists() && !assets.join(super::thumbs::DIR).exists(), "nothing kept in the library");
    assert_eq!(ed.read_with(cx, |ed, _| ed.core.doc.clone()), before);
    assert!(!image::web_pictures());
    assert!(cx.debug_bounds("load-picture-1").is_none() && cx.debug_bounds("load-picture-2").is_some());
    // The AI's tools still don't have it.
    assert_eq!(image::cached_in(&image::remote_dir(), one), None);
    crate::reply_pictures::remove_ours();
    assert!(!file.exists() && image::copy_of(one).is_none(), "gone at quit");
}

/// Then the setting is turned on: that picture is kept like any other,
/// without asking for it again.
#[gpui::test]
fn turned_on_one_loaded_before_is_kept(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-then-on");
    let asked = pretend(&[]);
    let url = "https://one.invalid/a.png";
    let (ed, cx) = show(&[url], cx);
    press("load-picture-1", cx);
    draw(&ed, cx);
    image::set_web_pictures(true);
    draw(&ed, cx);
    assert!(image::cached_in(&image::remote_dir(), url).is_some());
    assert_eq!(*asked.borrow(), [url]);
}

/// Sent on within the same website: followed. To another one: that isn't
/// asked; the box names it, and a second press asks it.
#[gpui::test]
fn another_website_is_asked_only_after_a_second_press(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-moved");
    let asked = pretend(&[
        ("http://one.invalid/a.png", "https://one.invalid/a.png"),
        ("https://one.invalid/b.png", "https://two.invalid/b.png"),
        ("https://two.invalid/b.png", "https://three.invalid/b.png"),
    ]);
    let (ed, cx) = show(&["http://one.invalid/a.png", "https://one.invalid/b.png"], cx);
    press("load-picture-1", cx);
    draw(&ed, cx);
    assert_eq!(asked.take(), ["http://one.invalid/a.png", "https://one.invalid/a.png"]);
    assert!(image::copy_of("http://one.invalid/a.png").is_some());
    press("load-picture-2", cx);
    draw(&ed, cx);
    assert_eq!(asked.take(), ["https://one.invalid/b.png"], "the other website isn't asked");
    assert_eq!(sent_on(&ed, "https://one.invalid/b.png", cx).as_deref(), Some("https://two.invalid/b.png"));
    press("load-picture-2", cx);
    draw(&ed, cx);
    assert_eq!(asked.take(), ["https://two.invalid/b.png"]);
    assert_eq!(sent_on(&ed, "https://one.invalid/b.png", cx).as_deref(), Some("https://three.invalid/b.png"));
}

/// With the setting on, as it always was: sent on, it's followed, and kept.
#[gpui::test]
fn with_web_pictures_on_they_load_by_themselves(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-on");
    image::set_web_pictures(true);
    let asked = pretend(&[("https://one.invalid/a.png", "https://two.invalid/a.png")]);
    let (_ed, _cx) = show(&["https://one.invalid/a.png"], cx);
    assert_eq!(*asked.borrow(), ["https://one.invalid/a.png", "https://two.invalid/a.png"]);
    assert!(image::cached_in(&image::remote_dir(), "https://one.invalid/a.png").is_some());
}

/// Turned off while a picture is on its way: the next address isn't asked.
#[gpui::test]
fn turned_off_meanwhile_nothing_more_is_asked(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-stop");
    image::set_web_pictures(true);
    let asked: Asked = Rc::default();
    let a = asked.clone();
    image::PRETEND.set(Some(Box::new(move |url| {
        a.borrow_mut().push(url.to_string());
        image::set_web_pictures(false);
        Ok(image::Reply::SentOn("https://two.invalid/a.png".into()))
    })));
    let (ed, cx) = show(&["https://one.invalid/a.png"], cx);
    draw(&ed, cx);
    assert_eq!(*asked.borrow(), ["https://one.invalid/a.png"]);
    assert!(cx.debug_bounds("web-pictures-off").is_some());
}

/// The box's "Settings…" opens Settings › Privacy.
#[gpui::test]
fn the_box_leads_to_the_setting(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-settings");
    let _look = crate::design::theme_tests::hold_look();
    let asked = pretend(&[]);
    let (ws, cx) = crate::reply_pictures::tests::open(cx);
    ws.update(cx, |ws, cx| {
        let blocks = vec![Block::new(BlockId(1), BlockKind::Image { src: URL.into(), alt: None, width: None })];
        ws.editor.update(cx, |ed, cx| ed.replace_doc(Document { blocks, ..Document::default() }, cx));
    });
    cx.run_until_parked();
    press("picture-settings-1", cx);
    ws.read_with(cx, |ws, _| {
        assert!(ws.settings.open);
        assert_eq!(crate::settings_overlay::SECTIONS[ws.settings.section], crate::settings_overlay::Section::Privacy);
    });
    assert!(asked.borrow().is_empty());
    // From the search's preview: the search closes, so it isn't left open
    // over the note with the keys going to the note.
    ws.update_in(cx, |ws, window, cx| {
        crate::settings_overlay::close_settings(ws, window, cx);
        crate::search_overlay::open_search(ws, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(crate::settings_overlay::OpenPrivacy);
    ws.read_with(cx, |ws, _| assert!(ws.settings.open && !ws.search.open));
}

/// A drawing at a web address waits like any picture there, whatever its
/// address ends in. One in a `data:` address, or at a `file:` one, is no
/// picture of a note's: never read, also with web pictures on.
#[gpui::test]
fn a_drawing_from_elsewhere_isnt_asked_for_or_read(cx: &mut TestAppContext) {
    let dir = crate::persistence::TestDir::new("web-pictures-svg");
    let _ = &dir;
    let asked = pretend(&[]);
    let web = ["https://one.invalid/a.svg", "HTTPS://one.invalid/A.SVG", "http://one.invalid/a.svgz", "https://one.invalid/draw?as=svg", "https://one.invalid/", " https://one.invalid/b.svg"];
    let (ed, cx) = show(&web, cx);
    cx.update(|_, cx| super::picture_sizes::read_ahead(web.iter().map(|w| w.to_string()).collect(), cx));
    draw(&ed, cx);
    assert!(asked.borrow().is_empty(), "{asked:?}");
    for url in web {
        assert!(ed.update(cx, |_, cx| matches!(image::web(url, cx), image::Web::Off(None))), "{url:?} waits");
    }
    image::set_web_pictures(true);
    let red = crate::persistence::assets_dir().parent().unwrap().join("red.svg");
    std::fs::write(&red, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><rect width="9" height="9" fill="#ff0000"/></svg>"##).unwrap();
    let path = red.display().to_string();
    for src in [
        "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4=".to_string(),
        "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>".into(),
        format!("file://{path}"),
        path.clone(),
        "../red.svg".into(),
        "//one.invalid/a.svg".into(),
        "ftp://one.invalid/a.svg".into(),
    ] {
        assert!(!image::is_remote(&src), "{src}");
        assert_eq!(image::file_of(&src), None, "{src}");
        assert_eq!(image::resolve(&src), image::resolve("no picture at all"), "{src}: refused, so never read");
        let blocks = vec![Block::new(BlockId(1), BlockKind::Image { src: src.clone(), alt: None, width: None })];
        ed.update(cx, |ed, _| ed.core.doc.blocks = blocks);
        draw(&ed, cx);
        assert!(asked.borrow().is_empty(), "{src}: {asked:?}");
    }
    // Drawn the same way, a web one is asked for: the loop above looked.
    ed.update(cx, |ed, _| ed.core.doc.blocks = vec![Block::new(BlockId(1), BlockKind::Image { src: web[0].into(), alt: None, width: None })]);
    draw(&ed, cx);
    assert_eq!(*asked.borrow(), [web[0]]);
}

/// "Load This Picture" on a drawing that names more addresses: that one is
/// asked for, and drawing it asks for nothing more.
#[gpui::test]
fn a_loaded_drawing_asks_for_nothing_more(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("web-pictures-svg-once");
    let (base, connected) = crate::reply_pictures::tests::server();
    let svg = format!(
        r##"<?xml-stylesheet href="{base}/a.css"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100" onload="fetch('{base}/b')">
        <style>@import url({base}/c.css); @font-face {{ font-family: q; src: url({base}/d.woff) }}</style><rect width="100" height="100" fill="#0000ff"/>
        <image width="100" height="100" href="{base}/e.png"/><image width="100" height="100" xlink:href="{base}/f.svg"/><use href="{base}/g.svg#a"/>
        <text y="50" font-family="q">x</text><script href="{base}/h.js"/><script>fetch("{base}/i")</script>
        <foreignObject width="9" height="9"><img xmlns="http://www.w3.org/1999/xhtml" src="{base}/j.png"/></foreignObject></svg>"##
    );
    let asked: Asked = Rc::default();
    let a = asked.clone();
    image::PRETEND.set(Some(Box::new(move |url| {
        a.borrow_mut().push(url.to_string());
        Ok(image::Reply::Picture { content_type: "image/svg+xml".into(), length: None, body: Box::new(std::io::Cursor::new(svg.clone().into_bytes())) })
    })));
    // Its address says PNG: what the website answers counts.
    let url = "https://one.invalid/a.png";
    let (ed, cx) = show(&[url], cx);
    press("load-picture-1", cx);
    let mut drawn = None;
    for _ in 0..200 {
        draw(&ed, cx);
        drawn = image::copy_of(url).and_then(|f| image::ready_bytes_for_tests(&f));
        if drawn.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let drawn = drawn.expect("drawn");
    assert_eq!(image::copy_of(url).unwrap().extension().unwrap(), "svg");
    // BGRA: blue all over but the letter, nothing red.
    assert_eq!(drawn[..4], [255, 0, 0, 255]);
    assert!(drawn.chunks(4).all(|p| p[2] < 100), "something from outside was drawn");
    assert_eq!(*asked.borrow(), [url]);
    assert_eq!(connected.load(std::sync::atomic::Ordering::SeqCst), 0, "asked for more");
    crate::reply_pictures::remove_ours();
}
