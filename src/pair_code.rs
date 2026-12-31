//! "Pair an iPhone" with a QR code (hub-tls.md §2; the owner's drawing,
//! 2026-12-28): the link the iPhone's Scan the Code reads, and the same
//! link to copy. The six digits stay beside it, for an iPhone whose Robora
//! is from before it could scan.

use crate::app::Workspace;
use crate::design::button::{Kind, button};
use crate::design::{color, dialog, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::sync::Arc;

/// The code on screen. Its link has the secret that pairs: never in its
/// debug form.
#[derive(Clone)]
pub struct PairQr {
    link: String,
    /// Squares a side, and the dark ones, row by row.
    side: usize,
    dark: Arc<[bool]>,
}

impl std::fmt::Debug for PairQr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PairQr({} squares a side)", self.side)
    }
}

impl PairQr {
    /// `None`: too long for a code (no address is).
    pub fn new(link: String) -> Option<PairQr> {
        // The least correction: larger squares, on a screen with no dirt.
        let code = qrcode::QrCode::with_error_correction_level(link.as_bytes(), qrcode::EcLevel::L).ok()?;
        let dark = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
        Some(PairQr { side: code.width(), dark, link })
    }

    /// Each row's dark runs: (row, first, how many).
    fn runs(&self) -> Vec<(usize, usize, usize)> {
        let mut out = vec![];
        for (y, row) in self.dark.chunks(self.side).enumerate() {
            let mut x = 0;
            for run in row.chunk_by(|a, b| a == b) {
                if run[0] {
                    out.push((y, x, run.len()));
                }
                x += run.len();
            }
        }
        out
    }
}

const BOX: f32 = 232.;

/// The code, black on white in every theme: a camera needs that.
fn picture(qr: &PairQr) -> impl IntoElement {
    let (runs, side) = (qr.runs(), qr.side);
    div()
        .id("pair-qr")
        .debug_selector(|| "pair-qr".into())
        .flex_none()
        .size(px(BOX))
        .rounded(px(shape::dialog_r()))
        .border_1()
        .border_color(color::border())
        .bg(white())
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    // Four light squares around it, as readers ask for. On
                    // half points: whole pixels on a Retina screen.
                    let square = (f32::from(b.size.width) / (side + 8) as f32 * 2.).floor() / 2.;
                    let left = b.origin + point(px(((f32::from(b.size.width) - square * side as f32) / 2.).floor()), px(((f32::from(b.size.height) - square * side as f32) / 2.).floor()));
                    for &(y, x, n) in &runs {
                        let at = left + point(px(x as f32 * square), px(y as f32 * square));
                        window.paint_quad(fill(Bounds::new(at, size(px(n as f32 * square), px(square))), black()));
                    }
                },
            )
            .size_full(),
        )
}

/// The page, over the "Sync with iPhone" card. `digits`: the six, for an
/// older iPhone app; `left`: seconds they work.
pub fn render(qr: &PairQr, digits: &str, left: u64, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let say = |t: String| div().text_size(px(shape::ui_text())).text_color(color::muted_foreground()).child(t);
    let link = qr.link.clone();
    let words = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(12.))
        .child(div().text_size(px(shape::ui_text())).font_weight(FontWeight::SEMIBOLD).child("Scan this with your iPhone"))
        .child(say("On your iPhone, open Limaci, choose Pair with Your Mac, then Scan the Code.".into()))
        .child(say("The code works once, for a few minutes. The connection is encrypted from the start.".into()));
    let page = dialog::surface("pair-page")
        .w(px(600f32.min(f32::from(window.viewport_size().width) - 48.)))
        .p(px(24.))
        .gap(px(18.))
        .child(div().text_size(px(shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child("Pair an iPhone"))
        .child(div().flex().items_center().gap(px(24.)).child(picture(qr)).child(words))
        .child(say("Can\u{2019}t scan? Copy the code as a link and paste it on your iPhone.".into()))
        .when(digits.len() == 6, |d| {
            d.child(div().id("pair-digits").debug_selector(|| "pair-digits".into()).child(say(format!("An older version on your iPhone? Type {} {} there. {}.", &digits[..3], &digits[3..], crate::phone::code_left(left)))))
        })
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(10.))
                .child(button("pair-copy-link", "Copy Link", Kind::Secondary, true).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(link.clone()))))
                .child(button("pair-done", "Done", Kind::Primary, true).on_click(cx.listener(|ws, _, _, cx| ws.cancel_pairing_code(cx)))),
        );
    dialog::backdrop()
        .id("pair-backdrop")
        .occlude()
        // Not the card under it: a click beside the page changes nothing.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(page)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::PairQr;

    /// What a camera would read: the finder squares in three corners, and
    /// the runs cover exactly the dark squares.
    #[test]
    fn the_code_is_drawn_as_it_is() {
        let qr = PairQr::new(format!("robora://pair?v=1&s={}", "x".repeat(200))).unwrap();
        let n = qr.side;
        for (x, y) in [(0, 0), (n - 7, 0), (0, n - 7)] {
            assert!((0..7).all(|i| qr.dark[y * n + x + i]), "a finder's edge at {x},{y}");
        }
        let mut again = vec![false; n * n];
        for (y, x, len) in qr.runs() {
            again[y * n + x..y * n + x + len].fill(true);
        }
        assert_eq!(again[..], qr.dark[..]);
    }

    #[test]
    fn its_debug_form_never_has_the_secret() {
        let qr = PairQr::new("robora://pair?s=secret-word".into()).unwrap();
        assert!(!format!("{qr:?}").contains("secret-word"));
    }

    #[test]
    fn a_link_too_long_for_a_code_gives_none() {
        assert!(PairQr::new("x".repeat(5000)).is_none());
    }
}
