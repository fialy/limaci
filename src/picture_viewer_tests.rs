use super::fit;

#[test]
fn it_fits_the_window_and_a_photo_never_grows() {
    assert_eq!(fit((100., 50.), (1000., 1000.), true), (1000., 500.));
    assert_eq!(fit((100., 50.), (1000., 100.), true), (200., 100.));
    assert_eq!(fit((100., 50.), (1000., 1000.), false), (100., 50.));
    assert_eq!(fit((4000., 2000.), (1000., 1000.), false), (1000., 500.));
}
