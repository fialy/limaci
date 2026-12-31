//! Pictures of the AI panel with drawings in an answer, to look at: drawn
//! off the screen, on a new library. `LSA_PICTURES_OUT=<folder> cargo test
//! drawings_to_look_at -- --ignored`.

use crate::agent_panel::ClaudeEvent;
use crate::app::Workspace;
use crate::chat::RunEvent;
use crate::persistence;
use gpui::{AppContext as _, HeadlessAppContext, WindowHandle, px, size};
use std::sync::Arc;
use std::time::Duration;

const LINE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 260 130" font-family="sans-serif" font-size="14"><g fill="none" stroke="currentColor" stroke-width="2"><circle cx="50" cy="65" r="28"/><circle cx="210" cy="65" r="28"/><path d="M80 65h98M170 57l8 8-8 8"/></g><g fill="currentColor" text-anchor="middle"><text x="50" y="70">Note</text><text x="210" y="70">Card</text><text x="129" y="52">makes</text></g></svg>"#;
const COLOUR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 260 90" font-family="sans-serif" font-size="13"><rect x="10" y="30" width="60" height="50" fill="#e07a5f"/><rect x="100" y="12" width="60" height="68" fill="#3d9970"/><rect x="190" y="45" width="60" height="35" fill="#3b7dd8"/><path d="M0 80h260" stroke="black"/></svg>"##;

fn rest(cx: &mut HeadlessAppContext) {
    for _ in 0..25 {
        cx.advance_clock(Duration::from_millis(60));
        cx.update(|cx| cx.refresh_windows());
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn save(cx: &mut HeadlessAppContext, w: WindowHandle<Workspace>, name: &str) {
    rest(cx);
    cx.capture_screenshot(w.into()).unwrap();
    let out = std::path::PathBuf::from(std::env::var("LSA_PICTURES_OUT").unwrap());
    cx.capture_screenshot(w.into()).unwrap().save(out.join(format!("{name}.png"))).unwrap();
}

#[test]
#[ignore]
fn drawings_to_look_at() {
    let Ok(out) = std::env::var("LSA_PICTURES_OUT") else { return };
    std::fs::create_dir_all(out).unwrap();
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("drawings-look");
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    for (paper, dark) in [(false, false), (false, true), (true, false), (true, true)] {
        for width in if paper { vec![420.] } else { vec![400., 560.] } {
            persistence::write_meta(crate::settings::COLOURS_KEY, if paper { "paper" } else { "grey" });
            persistence::write_meta("appearance", if dark { "dark" } else { "light" });
            let mut cx = HeadlessAppContext::with_platform(Arc::new(gpui_platform_apple::AppleTextSystem::new()), Arc::new(crate::design::icons::Assets), || {
                Ok(Some(Box::new(gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new()?)))
            });
            cx.update(|cx| {
                crate::app::init(cx);
                crate::editor::init(cx);
            });
            let w = cx.open_window(size(px(1100.), px(860.)), |window, cx| cx.new(|cx| Workspace::new_in(window, cx))).unwrap();
            let name = |what: &str| format!("{what}-{}{}-{width}", if paper { "paper-" } else { "" }, if dark { "dark" } else { "light" });
            let (tx, rx) = async_channel::unbounded();
            w.update(&mut cx, |ws, window, cx| {
                ws.agent_open = true;
                ws.set_agent_width(width, window, false);
                ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
                ws.set_agent_text("How does a note become a card?", cx);
                ws.send_agent_message(window, cx);
            })
            .unwrap();
            rest(&mut cx);
            let half = LINE.find("<circle").unwrap();
            let first = format!("A note makes a card:\n\n```svg\n{}", &LINE[..half]);
            let whole = format!("A note makes a card:\n\n```svg\n{LINE}\n```\n\nIn numbers:\n\n```svg\n{COLOUR}\n```\n\n![A tree in spring](https://example.com/pictures/tree.png?size=large)");
            tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta(first.clone()))).unwrap();
            save(&mut cx, w, &name("1-drawing"));
            tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta(whole[first.len()..].into()))).unwrap();
            tx.send_blocking(RunEvent::Claude(ClaudeEvent::Result { text: whole, is_error: false, session: None, resume_failed: false })).unwrap();
            save(&mut cx, w, &name("2-answer"));
            let (src, at) = w
                .update(&mut cx, |ws, _, cx| {
                    let ed = ws.reply_views.iter().max_by_key(|(i, _)| **i).unwrap().1.editor.read(cx);
                    let b = ed.core.doc.blocks.iter().find(|b| matches!(b.kind, learning_skills_core::BlockKind::Image { .. })).unwrap();
                    let learning_skills_core::BlockKind::Image { src, .. } = &b.kind else { unreachable!() };
                    (src.clone(), ed.images_for_tests(b.id).unwrap().center())
                })
                .unwrap();
            // Its menu.
            cx.update_window(w.into(), |_, window, cx| {
                for ev in [
                    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button: gpui::MouseButton::Right, position: at, click_count: 1, ..Default::default() }),
                    gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button: gpui::MouseButton::Right, position: at, click_count: 1, ..Default::default() }),
                ] {
                    window.dispatch_event(ev, cx);
                }
            })
            .unwrap();
            save(&mut cx, w, &name("3-menu"));
            w.update(&mut cx, |ws, _, cx| {
                let ed = ws.reply_views.iter().max_by_key(|(i, _)| **i).unwrap().1.editor.clone();
                ed.update(cx, |ed, cx| ed.close_context_menu(cx));
            })
            .unwrap();
            w.update(&mut cx, |ws, window, cx| ws.open_viewer(src, None, window, cx)).unwrap();
            save(&mut cx, w, &name("4-large"));
        }
    }
}
