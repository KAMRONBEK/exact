use super::*;

#[test]
fn seeded_a_drag_can_shift_buttons_only_with_the_same_frame_and_dpi() {
    let mut band = Band {
        dpi: 96,
        width: 640,
        ..Default::default()
    };
    let client = RECT {
        right: 710,
        bottom: 400,
        ..Default::default()
    };
    assert!(!band.shift(client, 96, true));
    assert!(!band.shift(client, 192, false));
    assert_eq!(band.width, 640);
    assert!(band.shift(client, 96, false));
    assert_eq!((band.width, band.height), (710, 400));
}
