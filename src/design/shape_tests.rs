//! A theme changes colours only: every size, corner and time is the same
//! in all of them (the owner, 2026-12-30: "when i switch between themes
//! size of the settings en fonts change").

use super::{motion, shadow, shape};
use crate::theme::{self, Theme};

#[test]
fn a_theme_changes_no_shape_size_or_time() {
    let was = theme::dark();
    for dark in [false, true] {
        theme::set_dark(dark);
        for t in Theme::ALL {
            theme::set_theme(t);
            let at = format!("{t:?} dark={dark}");
            assert_eq!((shape::radius(), shape::radius_small()), (6., 4.), "{at}");
            assert_eq!([shape::ui_text(), shape::ui_small(), shape::ui_caption(), shape::dialog_title()], [13., 12., 11., 17.], "{at}");
            assert_eq!([shape::dialog_r(), shape::card_r(), shape::menu_r(), shape::tip_r(), shape::composer_r(), shape::toast_r()], [10., 10., 10., 10., 12., 8.], "{at}");
            assert_eq!((motion::pop().as_millis(), motion::settle().as_millis()), (150, 150), "{at}");
            assert_eq!(shadow::focus(), vec![shadow::ring(super::color::ring(), 1.)], "{at}");
        }
    }
    theme::set_theme(Theme::Default);
    theme::set_dark(was);
}
