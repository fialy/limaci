//! A reply's pictures, in a whole `Workspace` with a fake `claude` run and
//! a local server that counts what's asked of it.

use crate::agent_panel::ClaudeEvent;
use crate::app::Workspace;
use crate::chat::RunEvent;
use crate::editor::image;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use learning_skills_core::BlockKind;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A server on this Mac that answers every request with a small PNG, and
/// counts them.
pub(crate) fn server() -> (String, Arc<AtomicUsize>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let n = asked.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            n.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let mut png = Vec::new();
            image_png(&mut png);
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n", png.len()).as_bytes());
            let _ = s.write_all(&png);
        }
    });
    (base, asked)
}

fn image_png(out: &mut Vec<u8>) {
    let img = ::image::RgbaImage::from_pixel(4, 4, ::image::Rgba([200, 30, 30, 255]));
    img.write_to(&mut std::io::Cursor::new(out), ::image::ImageFormat::Png).unwrap();
}

pub(crate) fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    // The question before a link opens is asked in the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (ws, cx)
}

/// A reply of `md`, drawn in the panel, and its blocks as shown.
pub(crate) fn reply(ws: &Entity<Workspace>, md: &str, cx: &mut VisualTestContext) -> Vec<learning_skills_core::Block> {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("Show me a chart.", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta(md.into()))).unwrap();
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Result { text: md.into(), is_error: false, session: None, resume_failed: false })).unwrap();
    cx.run_until_parked();
    settle(cx);
    ws.read_with(cx, |ws, cx| {
        let i = ws.chat.read(cx).agent_log.len() - 1;
        ws.reply_views.get(&i).expect("the reply is drawn").editor.read(cx).core.doc.blocks.clone()
    })
}

/// Time for a download to start and end.
pub(crate) fn settle(cx: &mut VisualTestContext) {
    for _ in 0..20 {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub(crate) fn guard(name: &str) -> impl Sized {
    image::set_web_pictures(true);
    // The look first, and let go last: the folder goes while it's held.
    let look = crate::design::theme_tests::hold_look();
    (crate::persistence::TestDir::new(&format!("reply-pics-{name}")), look)
}

fn press(what: String, cx: &mut VisualTestContext) {
    let b = cx.debug_bounds(Box::leak(what.clone().into_boxed_str())).unwrap_or_else(|| panic!("{what} is shown"));
    cx.simulate_click(b.center(), Modifiers::none());
    settle(cx);
}

/// A web picture in a reply is a box that says where it is. Being shown
/// asks nothing of anyone, with "Load pictures from the web" on (`guard`),
/// and also with a copy of it here; only its own button loads it.
#[gpui::test]
fn a_web_picture_in_a_reply_is_loaded_only_by_its_button(cx: &mut TestAppContext) {
    let _g = guard("web");
    let (base, asked) = server();
    let (ws, cx) = open(cx);
    image::set_web_pictures(true);
    let url = format!("{base}/p.png?q=my%20note");
    // A copy a note left: still not shown by itself.
    let remote = crate::persistence::assets_dir().join("remote");
    std::fs::create_dir_all(&remote).unwrap();
    let copied = format!("{base}/copied.png");
    let mut png = Vec::new();
    image_png(&mut png);
    std::fs::write(remote.join(format!("{}.png", image::url_hash(&copied))), &png).unwrap();
    let blocks = reply(&ws, &format!("![chart]({url})\n\n![]({copied})"), cx);
    assert_eq!(asked.load(Ordering::SeqCst), 0, "nothing was asked of the server");
    for b in &blocks {
        assert!(matches!(b.kind, BlockKind::Image { .. }), "{:?}", b.kind);
        assert!(cx.debug_bounds(Box::leak(format!("load-picture-{}", b.id.0).into_boxed_str())).is_some(), "its box and button");
    }
    // The setting off and on again, and another answer: nothing either.
    image::set_web_pictures(false);
    settle(cx);
    image::set_web_pictures(true);
    settle(cx);
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    press(format!("load-picture-{}", blocks[0].id.0), cx);
    assert_eq!(asked.load(Ordering::SeqCst), 1, "its button, once");
    assert!(cx.debug_bounds(Box::leak(format!("picture-frame-{}", blocks[0].id.0).into_boxed_str())).is_some(), "shown");
    assert!(cx.debug_bounds(Box::leak(format!("load-picture-{}", blocks[1].id.0).into_boxed_str())).is_some(), "the other one waits for its own");
    assert!(image::cached_in(&remote, &url).is_none(), "nothing is left in the library");
}

/// Copied and pasted in a note, it's a link: never a picture that the
/// setting would then fetch.
#[gpui::test]
fn a_web_picture_copied_from_a_reply_is_a_link(cx: &mut TestAppContext) {
    let _g = guard("web-copy");
    let (base, asked) = server();
    let (ws, cx) = open(cx);
    image::set_web_pictures(true);
    let url = format!("{base}/p.png?q=my%20note");
    reply(&ws, &format!("Before.\n\n![chart]({url})\n\nAfter."), cx);
    let i = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.len() - 1);
    let ed = ws.read_with(cx, |ws, _| ws.reply_views.get(&i).unwrap().editor.clone());
    for whole in [true, false] {
        ed.update_in(cx, |ed, window, cx| {
            if whole {
                ed.core.select_all();
            } else {
                let b = ed.core.doc.blocks[1].id;
                ed.core.sel = Some(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: b, offset: 0 }));
            }
            window.focus(&ed.focus.clone(), cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-c");
        let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
        assert!(text.contains(&format!("[chart]({url})")) && !text.contains("!["), "{text}");
        let pasted = learning_skills_core::format::markdown::from_markdown(&text);
        assert!(!pasted.iter().any(|b| matches!(b.kind, BlockKind::Image { .. })), "{pasted:?}");
    }
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    // Words and an address made to end the link early.
    let evil = learning_skills_core::Block::new(
        learning_skills_core::BlockId(1),
        BlockKind::Image { src: "https://a.invalid/x)![](https://b.invalid/y".into(), alt: Some("![](https://c.invalid/z)".into()), width: None },
    );
    let out = super::copied("![![](https://c.invalid/z)](https://a.invalid/x)![](https://b.invalid/y)".into(), &[evil]);
    assert!(!learning_skills_core::format::markdown::from_markdown(&out).iter().any(|b| matches!(b.kind, BlockKind::Image { .. })), "{out}");
}

/// Its menu opens it in the browser (after a yes, as a link) and copies its
/// address.
#[gpui::test]
fn a_web_pictures_menu_reaches_its_address(cx: &mut TestAppContext) {
    let _g = guard("web-menu");
    let (base, asked) = server();
    let (ws, cx) = open(cx);
    let url = format!("{base}/p.png");
    let blocks = reply(&ws, &format!("![chart]({url})"), cx);
    let menu = |cx: &mut VisualTestContext| {
        let at = cx.debug_bounds(Box::leak(format!("load-picture-{}", blocks[0].id.0).into_boxed_str())).unwrap();
        let p = gpui::point(at.center().x, at.origin.y - gpui::px(20.));
        cx.simulate_mouse_down(p, gpui::MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(p, gpui::MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    };
    menu(cx);
    press("reply-pic-address".into(), cx);
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some(url.as_str()));
    menu(cx);
    press("reply-pic-browser".into(), cx);
    cx.simulate_prompt_answer("Open");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some(url.as_str()));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn only_a_file_in_assets_is_drawn(cx: &mut TestAppContext) {
    let _g = guard("files");
    let (ws, cx) = open(cx);
    let assets = crate::persistence::assets_dir();
    std::fs::create_dir_all(&assets).unwrap();
    let mut png = Vec::new();
    image_png(&mut png);
    std::fs::write(assets.join("ours.png"), &png).unwrap();
    let outside = assets.parent().unwrap().join("outside.png");
    std::fs::write(&outside, &png).unwrap();
    let md = format!(
        "![ours](ours.png)\n\n![from the root]({})\n\n![up](../outside.png)\n\n![in a folder](sub/ours.png)",
        outside.display()
    );
    let blocks = reply(&ws, &md, cx);
    assert!(matches!(&blocks[0].kind, BlockKind::Image { src, .. } if src == "ours.png"), "drawn: {:?}", blocks[0].kind);
    let words: Vec<_> = blocks[1..].iter().map(|b| (matches!(b.kind, BlockKind::Image { .. }), b.text.text.clone())).collect();
    assert_eq!(words[..3], [(false, "from the root".into()), (false, "up".into()), (false, "in a folder".into())]);
}

/// A note's web picture is fetched as before.
#[gpui::test]
fn a_notes_web_picture_is_as_today(cx: &mut TestAppContext) {
    let _g = guard("note");
    let (base, asked) = server();
    let (ws, cx) = open(cx);
    // Off at first, read at start (`app::init`): turned on here.
    image::set_web_pictures(true);
    let url = format!("{base}/note.png");
    ws.update_in(cx, |ws, window, cx| {
        let id = ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("SYNC TEST picture", None).unwrap();
            sh.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(&format!("![a tree]({url})"));
            id
        });
        ws.open(id, window, cx);
    });
    cx.run_until_parked();
    settle(cx);
    assert!(matches!(&ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[0].kind.clone()), BlockKind::Image { .. }));
    assert_eq!(asked.load(Ordering::SeqCst), 1, "downloaded");
}

/// Pictures inside another block too (a callout's, say): a web one stays
/// a picture, to be shown as its box; a path of someone else's is words.
#[::core::prelude::v1::test]
fn a_picture_inside_another_block_too() {
    use learning_skills_core::{Block, BlockId};
    let _dir = crate::persistence::TestDir::new("reply-pics-inside");
    let pic = Block::new(BlockId(2), BlockKind::Image { src: "https://example.invalid/p.png".into(), alt: Some("inside".into()), width: None });
    let mut outer = Block::new(BlockId(1), BlockKind::Quote);
    let other = Block::new(BlockId(3), BlockKind::Image { src: "/etc/x.png".into(), alt: Some("a path".into()), width: None });
    let odd = Block::new(BlockId(4), BlockKind::Image { src: "https://[".into(), alt: Some("no address".into()), width: None });
    outer.children = vec![pic, other, odd];
    let mut blocks = vec![outer];
    super::only_safe_pictures(&mut blocks);
    let b = &blocks[0].children;
    assert!(matches!(&b[0].kind, BlockKind::Image { src, .. } if src == "https://example.invalid/p.png"));
    assert!(matches!(b[1].kind, BlockKind::Text) && b[1].text.text == "a path" && b[1].text.runs[0].marks.link.is_none());
    assert!(matches!(b[2].kind, BlockKind::Text) && b[2].text.text == "no address");
    // On its way into a note: its words, as a link.
    let out = super::as_written(blocks[0].children[..1].to_vec());
    assert_eq!((out[0].text.text.as_str(), out[0].text.runs[0].marks.link.as_deref()), ("inside", Some("https://example.invalid/p.png")));
}
