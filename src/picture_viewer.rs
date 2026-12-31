//! A picture of an AI reply, large, over the window: the rest dimmed, the
//! picture drawn again at the size it's shown, so it's sharp. A click or Esc
//! closes it, and the keys go back where they were.

use crate::app::Workspace;
use crate::design::{color, shape};
use crate::editor::image;
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Free at the window's edges, and round a drawing in its card.
const MARGIN: f32 = 40.;
const PAD: f32 = 24.;
/// The most device pixels a side is drawn at.
const MOST: f32 = 6000.;

pub struct Viewer {
    src: String,
    pub focus: FocusHandle,
    /// What had the keys before.
    back: Option<FocusHandle>,
    /// What's drawn: of which file, and how wide.
    drawn: Option<(PathBuf, u32, Arc<RenderImage>)>,
    /// Being drawn, or tried and failed.
    asked: Option<(PathBuf, u32)>,
    running: bool,
    _keys: Subscription,
}

/// The size a picture of `(w, h)` is shown at in `room`: as large as fits,
/// but a photo (`!grows`) no larger than it is.
fn fit((w, h): (f32, f32), room: (f32, f32), grows: bool) -> (f32, f32) {
    let k = (room.0 / w).min(room.1 / h);
    let k = if grows { k } else { k.min(1.) };
    ((w * k).max(1.), (h * k).max(1.))
}

impl Workspace {
    pub(crate) fn open_viewer(&mut self, src: String, back: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.viewer.take() {
            let_go(old, cx);
        }
        let focus = cx.focus_handle();
        // The keys gone somewhere else (a menu, the search): it closes and
        // leaves them there. Another app in front changes nothing.
        let keys = cx.on_blur(&focus, window, |ws, window, cx| {
            if ws.viewer.as_ref().is_some_and(|v| !v.focus.is_focused(window))
                && let Some(v) = ws.viewer.take()
            {
                let_go(v, cx);
                cx.notify();
            }
        });
        window.focus(&focus, cx);
        self.viewer = Some(Viewer { src, focus, back, drawn: None, asked: None, running: false, _keys: keys });
        cx.notify();
    }

    pub(crate) fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.viewer.take() else { return };
        match &v.back {
            Some(b) => window.focus(b, cx),
            None => self.refocus_editor(window, cx),
        }
        let_go(v, cx);
        cx.notify();
    }

    /// The picture drawn `width` device pixels wide, off the main thread;
    /// one at a time, the last one shown until then.
    fn draw_viewer(&mut self, path: PathBuf, width: u32, cx: &mut Context<Self>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let ask = (path.clone(), width);
        if v.running || v.asked.as_ref() == Some(&ask) {
            return;
        }
        v.asked = Some(ask);
        v.running = true;
        let id = v.focus.clone();
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let img = cx.background_executor().spawn(async move { image::decode_large(&p, width) }).await;
            let _ = this.update(cx, |ws, cx| {
                let Some(v) = ws.viewer.as_mut().filter(|v| v.focus == id) else { return };
                v.running = false;
                if let Some(img) = img
                    && let Some((_, _, old)) = v.drawn.replace((path, width, Arc::new(img)))
                {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn let_go(v: Viewer, cx: &mut App) {
    if let Some((_, _, img)) = v.drawn {
        cx.drop_image(img, None);
    }
}

pub fn render(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let v = ws.viewer.as_ref()?;
    // In the colours of now, also if they changed while it's open.
    let src = crate::reply_pictures::src_now(&v.src);
    let path = if image::is_remote(&src) { image::reply_copy(&src)? } else { image::resolve(&src) };
    let svg = image::is_svg(&path);
    let line = crate::reply_pictures::is_line(&path);
    let own = v.drawn.as_ref().map(|(_, _, i)| i.size(0)).map(|s| (s.width.0 as f32, s.height.0 as f32));
    let known = image::known(&path).and_then(|k| k.1).map(|(w, h)| (w as f32, h as f32));
    let size = known.or_else(|| crate::reply_pictures::drawn_hash(Path::new(&src)).and_then(|h| crate::reply_pictures::shape_of(&h))).or(own).unwrap_or((400., 300.));
    let view = window.viewport_size();
    let pad = if svg { PAD } else { 0. };
    let room = |side: Pixels| (f32::from(side) - 2. * (MARGIN + pad)).max(40.);
    let (w, h) = fit(size, (room(view.width), room(view.height)), svg);
    let scale = window.scale_factor().min(MOST / w.max(h));
    let shown = v.drawn.clone();
    let failed = !v.running && v.asked.is_some() && shown.is_none();
    let focus = v.focus.clone();
    ws.draw_viewer(path, (w * scale).ceil().max(1.) as u32, cx);
    let card = div()
        .debug_selector(|| "viewer-picture".into())
        .w(px(w + 2. * pad))
        .h(px(h + 2. * pad))
        .rounded(px(shape::radius()))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .when(svg && !line, |d| d.bg(gpui::white()))
        .when(line, |d| d.bg(color::agent_surface()).border_1().border_color(color::border()))
        .map(|d| match shown {
            Some((_, _, i)) => d.child(img(ImageSource::Render(i)).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain)),
            None if failed => d.bg(color::muted()).text_size(px(shape::ui_text())).text_color(color::muted_foreground()).child("This picture can\u{2019}t be shown now"),
            None => d.when(!svg, |d| d.bg(color::muted())),
        });
    let el = div()
        .id("picture-viewer")
        .debug_selector(|| "picture-viewer".into())
        .aria_label("Picture, larger. Click or press Escape to close.")
        .absolute()
        .inset_0()
        .occlude()
        .bg(color::scrim())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .track_focus(&focus)
        // Before anything else Esc does (stopping the AI).
        .on_action(cx.listener(|ws, _: &crate::app::StopAiOnEscape, window, cx| ws.close_viewer(window, cx)))
        .on_key_down(cx.listener(|ws, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" {
                cx.stop_propagation();
                ws.close_viewer(window, cx);
            }
        }))
        .on_click(cx.listener(|ws, _, window, cx| {
            crate::agent_click::link_opened();
            ws.close_viewer(window, cx);
        }))
        .child(card);
    Some(el.into_any_element())
}

#[cfg(test)]
#[path = "picture_viewer_tests.rs"]
mod tests;
