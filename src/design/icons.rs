//! Icons: SVGs from `assets/icons/` (Lucide, ISC; see THIRD_PARTY.md),
//! compiled into the binary and served to GPUI through [`Assets`].
//!
//! Draw one with [`icon`]: `icon("file-text", 18., color::sidebar_text())`.
//! GPUI paints an SVG as a mask in the element's text colour, so Lucide's
//! `stroke="currentColor"` takes whatever colour is passed here.
//!
//! Every icon's lines are [`LINE`] points thick, at any size: the path
//! carries the stroke width that needs (`icons/<name>@<width>.svg`), and
//! [`Assets`] writes it into the SVG as it loads.

use gpui::{AssetSource, Hsla, SharedString, Styled, Svg, px, svg};
use std::borrow::Cow;

/// Every icon, by the path GPUI asks for (`icons/<name>.svg`).
const ICONS: &[(&str, &[u8])] = &[
    ("icons/chevron-down.svg", include_bytes!("../../assets/icons/chevron-down.svg")),
    ("icons/chevron-right.svg", include_bytes!("../../assets/icons/chevron-right.svg")),
    ("icons/copy.svg", include_bytes!("../../assets/icons/copy.svg")),
    ("icons/lock.svg", include_bytes!("../../assets/icons/lock.svg")),
    ("icons/lock-open.svg", include_bytes!("../../assets/icons/lock-open.svg")),
    ("icons/ellipsis.svg", include_bytes!("../../assets/icons/ellipsis.svg")),
    ("icons/grip-vertical.svg", include_bytes!("../../assets/icons/grip-vertical.svg")),
    ("icons/file.svg", include_bytes!("../../assets/icons/file.svg")),
    ("icons/file-plus.svg", include_bytes!("../../assets/icons/file-plus.svg")),
    ("icons/file-text.svg", include_bytes!("../../assets/icons/file-text.svg")),
    ("icons/graduation-cap.svg", include_bytes!("../../assets/icons/graduation-cap.svg")),
    ("icons/message-circle.svg", include_bytes!("../../assets/icons/message-circle.svg")),
    ("icons/chevron-left.svg", include_bytes!("../../assets/icons/chevron-left.svg")),
    ("icons/panel-left.svg", include_bytes!("../../assets/icons/panel-left.svg")),
    ("icons/play.svg", include_bytes!("../../assets/icons/play.svg")),
    ("icons/pause.svg", include_bytes!("../../assets/icons/pause.svg")),
    ("icons/square.svg", include_bytes!("../../assets/icons/square.svg")),
    ("icons/log-face.svg", include_bytes!("../../assets/icons/log-face.svg")),
    ("icons/log-open-rim.svg", include_bytes!("../../assets/icons/log-open-rim.svg")),
    ("icons/log-open-outer.svg", include_bytes!("../../assets/icons/log-open-outer.svg")),
    ("icons/log-open-inner.svg", include_bytes!("../../assets/icons/log-open-inner.svg")),
    ("icons/log-open-heart.svg", include_bytes!("../../assets/icons/log-open-heart.svg")),
    ("icons/pencil.svg", include_bytes!("../../assets/icons/pencil.svg")),
    ("icons/pin.svg", include_bytes!("../../assets/icons/pin.svg")),
    ("icons/pin-off.svg", include_bytes!("../../assets/icons/pin-off.svg")),
    ("icons/plus.svg", include_bytes!("../../assets/icons/plus.svg")),
    ("icons/square-pen.svg", include_bytes!("../../assets/icons/square-pen.svg")),
    ("icons/rotate-ccw-clock.svg", include_bytes!("../../assets/icons/rotate-ccw-clock.svg")),
    ("icons/rotate-ccw.svg", include_bytes!("../../assets/icons/rotate-ccw.svg")),
    ("icons/loader-circle.svg", include_bytes!("../../assets/icons/loader-circle.svg")),
    ("icons/x.svg", include_bytes!("../../assets/icons/x.svg")),
    ("icons/search.svg", include_bytes!("../../assets/icons/search.svg")),
    ("icons/trash.svg", include_bytes!("../../assets/icons/trash.svg")),
    ("icons/mic.svg", include_bytes!("../../assets/icons/mic.svg")),
    ("icons/smartphone.svg", include_bytes!("../../assets/icons/smartphone.svg")),
    ("icons/laptop.svg", include_bytes!("../../assets/icons/laptop.svg")),
    ("icons/image.svg", include_bytes!("../../assets/icons/image.svg")),
    ("icons/image-off.svg", include_bytes!("../../assets/icons/image-off.svg")),
    ("icons/arrow-up.svg", include_bytes!("../../assets/icons/arrow-up.svg")),
    ("icons/arrow-down.svg", include_bytes!("../../assets/icons/arrow-down.svg")),
    ("icons/check.svg", include_bytes!("../../assets/icons/check.svg")),
    ("icons/alert-circle.svg", include_bytes!("../../assets/icons/alert-circle.svg")),
    ("icons/globe.svg", include_bytes!("../../assets/icons/globe.svg")),
    ("icons/terminal.svg", include_bytes!("../../assets/icons/terminal.svg")),
    ("icons/settings.svg", include_bytes!("../../assets/icons/settings.svg")),
    ("icons/app-window.svg", include_bytes!("../../assets/icons/app-window.svg")),
    ("icons/columns-2.svg", include_bytes!("../../assets/icons/columns-2.svg")),
    ("icons/bold.svg", include_bytes!("../../assets/icons/bold.svg")),
    ("icons/italic.svg", include_bytes!("../../assets/icons/italic.svg")),
    ("icons/underline.svg", include_bytes!("../../assets/icons/underline.svg")),
    ("icons/strikethrough.svg", include_bytes!("../../assets/icons/strikethrough.svg")),
    ("icons/code.svg", include_bytes!("../../assets/icons/code.svg")),
    ("icons/link.svg", include_bytes!("../../assets/icons/link.svg")),
    ("icons/type.svg", include_bytes!("../../assets/icons/type.svg")),
    ("icons/heading-1.svg", include_bytes!("../../assets/icons/heading-1.svg")),
    ("icons/heading-2.svg", include_bytes!("../../assets/icons/heading-2.svg")),
    ("icons/heading-3.svg", include_bytes!("../../assets/icons/heading-3.svg")),
    ("icons/list.svg", include_bytes!("../../assets/icons/list.svg")),
    ("icons/list-ordered.svg", include_bytes!("../../assets/icons/list-ordered.svg")),
    ("icons/list-todo.svg", include_bytes!("../../assets/icons/list-todo.svg")),
    ("icons/user.svg", include_bytes!("../../assets/icons/user.svg")),
    ("icons/log-in.svg", include_bytes!("../../assets/icons/log-in.svg")),
    ("icons/log-out.svg", include_bytes!("../../assets/icons/log-out.svg")),
    ("icons/package.svg", include_bytes!("../../assets/icons/package.svg")),
    ("icons/circle-question-mark.svg", include_bytes!("../../assets/icons/circle-question-mark.svg")),
    ("icons/audio-lines.svg", include_bytes!("../../assets/icons/audio-lines.svg")),
    ("icons/camera.svg", include_bytes!("../../assets/icons/camera.svg")),
    ("icons/circle-arrow-up.svg", include_bytes!("../../assets/icons/circle-arrow-up.svg")),
    ("icons/cloud-upload.svg", include_bytes!("../../assets/icons/cloud-upload.svg")),
    ("icons/corner-down-right.svg", include_bytes!("../../assets/icons/corner-down-right.svg")),
    ("icons/file-down.svg", include_bytes!("../../assets/icons/file-down.svg")),
    ("icons/house.svg", include_bytes!("../../assets/icons/house.svg")),
    ("icons/list-tree.svg", include_bytes!("../../assets/icons/list-tree.svg")),
    ("icons/message-circle-question-mark.svg", include_bytes!("../../assets/icons/message-circle-question-mark.svg")),
    ("icons/panel-top.svg", include_bytes!("../../assets/icons/panel-top.svg")),
    ("icons/paperclip.svg", include_bytes!("../../assets/icons/paperclip.svg")),
    ("icons/printer.svg", include_bytes!("../../assets/icons/printer.svg")),
    ("icons/quote.svg", include_bytes!("../../assets/icons/quote.svg")),
    ("icons/share.svg", include_bytes!("../../assets/icons/share.svg")),
    ("icons/snail.svg", include_bytes!("../../assets/icons/snail.svg")),
    ("icons/snail-off.svg", include_bytes!("../../assets/icons/snail-off.svg")),
    ("icons/table.svg", include_bytes!("../../assets/icons/table.svg")),
    ("icons/palette.svg", include_bytes!("../../assets/icons/palette.svg")),
    ("icons/keyboard.svg", include_bytes!("../../assets/icons/keyboard.svg")),
    ("icons/info.svg", include_bytes!("../../assets/icons/info.svg")),
];

/// How thick an icon's lines are drawn, in points.
const LINE: f32 = 1.25;
/// The widest stroke, on the icons' grid: wider, small ones clog.
const WIDEST: f32 = 2.5;
/// The icons' grid.
const GRID: f32 = 24.;
/// The stroke width in the files.
const STROKE: &str = "stroke-width=\"2\"";
/// The gap in `snail-off`, beside its slash: 1.3 of the line.
const GAP: &str = "stroke-width=\"2.6\"";

/// The stroke width, on the grid, that draws `LINE` at `size` points.
fn stroke(size: f32) -> f32 {
    (LINE * GRID / size).min(WIDEST)
}

/// What [`icon`] asks for: the file, and the stroke width to load it with.
fn path(name: &str, size: f32) -> String {
    format!("icons/{name}@{:.3}.svg", stroke(size))
}

/// `svg` with its lines `width` wide. The filled shapes (`log-*`) have
/// none: they stay as they are.
fn with_stroke(svg: &'static [u8], width: f32) -> Cow<'static, [u8]> {
    match std::str::from_utf8(svg) {
        Ok(text) if text.contains(STROKE) => {
            let drawn = text.replace(STROKE, &format!("stroke-width=\"{width}\"")).replace(GAP, &format!("stroke-width=\"{:.3}\"", width * 1.3));
            Cow::Owned(drawn.into_bytes())
        }
        _ => Cow::Borrowed(svg),
    }
}

/// The app's asset source: register with `Application::with_assets(Assets)`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let find = |path: &str| ICONS.iter().find(|(p, _)| *p == path).map(|(_, b)| *b);
        let asked = path.strip_suffix(".svg").and_then(|p| p.rsplit_once('@')).and_then(|(p, w)| Some((p, w.parse::<f32>().ok()?)));
        Ok(match asked {
            Some((name, width)) => find(&format!("{name}.svg")).map(|b| with_stroke(b, width)),
            None => find(path).map(Cow::Borrowed).or_else(|| crate::live_button::svg_of(path).map(|s| Cow::Borrowed(s.as_bytes()))).or_else(|| crate::line_mark::svg_of(path).or_else(|| crate::thinking_mark::svg_of(path)).map(|s| Cow::Owned(s.into_bytes()))),
        })
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}

/// An icon `size` points square, in `color`. `name` is the file name in
/// `assets/icons/` without `.svg`. An unknown name draws nothing (and
/// GPUI logs the failed load).
pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(SharedString::from(path(name, size)))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_loads_and_is_svg() {
        for (path, _) in ICONS {
            let bytes = Assets.load(path).unwrap().expect(path);
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.contains("<svg") && text.contains("currentColor"), "{path}");
        }
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
        assert_eq!(Assets.list("icons/").unwrap().len(), ICONS.len());
    }

    fn drawn(name: &str, size: f32) -> String {
        String::from_utf8(Assets.load(&path(name, size)).unwrap().expect(name).into_owned()).unwrap()
    }

    #[test]
    fn lines_are_one_thickness_at_every_size() {
        for (size, width) in [(16., "1.875"), (14., "2.143"), (15., "2"), (12., "2.5"), (10., "2.5"), (20., "1.5")] {
            let svg = drawn("x", size);
            assert!(svg.contains(&format!("stroke-width=\"{width}\"")), "{size}: {svg}");
            assert_eq!(svg.matches("stroke-width").count(), 1);
        }
        for size in [12_f32, 13., 14., 15., 16., 18., 20.] {
            assert!((stroke(size) * size / GRID - LINE).abs() < 0.001, "{size}");
        }
        assert!(Assets.load(&path("missing", 16.)).unwrap().is_none());
    }

    #[test]
    fn every_line_icon_takes_the_width_and_the_others_never_change() {
        for (file, bytes) in ICONS {
            let name = file.trim_start_matches("icons/").trim_end_matches(".svg");
            if name.starts_with("log-face") || name.starts_with("log-open") {
                assert_eq!(drawn(name, 16.).as_bytes(), *bytes, "{name}");
            } else {
                assert!(drawn(name, 16.).contains("stroke-width=\"1.875\""), "{name}");
            }
        }
        // The gap in the crossed snail keeps to its line: 1.3 of it.
        assert!(drawn("snail-off", 12.).contains("stroke-width=\"3.250\""));
        assert!(drawn("snail-off", 16.).contains("stroke-width=\"2.438\""));
    }

    /// The AI's icon: the snail, in lines alone and as thick as all others.
    #[test]
    fn the_ais_snail_is_drawn_in_lines() {
        let svg = drawn("snail", 16.);
        assert_eq!((svg.matches("<path").count(), svg.matches("stroke-width").count()), (3, 1));
        assert!(svg.contains("fill=\"none\"") && !svg.contains("opacity"));
        for old in ["circles", "circles-off", "sparkle", "spark-off"] {
            assert!(Assets.load(&format!("icons/{old}.svg")).unwrap().is_none(), "{old} is gone");
        }
        // Crossed out: the menu's item and the mark after a title. A name
        // with no file would draw nothing.
        let lock_ui = include_str!("../ai_lock_ui.rs");
        assert!(lock_ui.contains("{ \"snail-off\" }") && lock_ui.contains("icon(\"snail-off\""));
    }

    #[test]
    fn play_pause_and_end_are_filled() {
        for name in ["play", "pause", "square"] {
            assert!(drawn(name, 16.).contains("fill=\"currentColor\""), "{name}");
        }
    }
}
