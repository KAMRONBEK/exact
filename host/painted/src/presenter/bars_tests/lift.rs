use super::*;

/// The dark scheme: with no device palette told, the light pair has one
/// white for both colours.
fn dark_barred() -> (Presenter<Nothing>, Rc<RefCell<Vec<Pixmap>>>, ViewId) {
    let (mut p, pictures) = barred(APP);
    p.set_system_scheme(true);
    p.clock(1000.);
    p.reader_bars(1.0).unwrap();
    let list = id(&p, "list");
    (p, pictures, list)
}

/// Crossing the scroll threshold, the top bar's colour moves to its "on
/// scroll" colour over a few frames, as Compose's does: the shell is told
/// at each new instant, then once at rest, and scrolled back it moves back.
#[test]
fn the_top_bars_colour_moves_to_its_on_scroll_colour_and_back() {
    let (mut p, pictures, list) = dark_barred();
    let rest = bar_colour(&pictures);
    p.scroll_to(list, (0.0, 300.0));
    p.reader_bars(1.0).expect("crossed");
    assert_eq!(bar_colour(&pictures), rest, "it leaves from where it was");
    assert!(p.needs_animation_frame(), "the colour owes frames");
    assert_eq!(p.reader_bars(1.0), None, "the same instant is told once");
    // Near black, Oklab's first steps are below a byte of sRGB.
    p.clock(1048.);
    p.reader_bars(1.0).expect("a new instant");
    let between = bar_colour(&pictures);
    p.clock(1500.);
    p.reader_bars(1.0).expect("at rest");
    let scrolled = bar_colour(&pictures);
    assert_ne!(rest, scrolled, "surface, then surfaceContainer");
    assert!(
        between != rest && between != scrolled,
        "{rest:?} {between:?} {scrolled:?}"
    );
    for c in 0..3 {
        let (lo, hi) = (rest[c].min(scrolled[c]), rest[c].max(scrolled[c]));
        assert!(
            (lo..=hi).contains(&between[c]),
            "{rest:?} {between:?} {scrolled:?}"
        );
    }
    assert!(!p.needs_animation_frame());
    assert_eq!(p.reader_bars(1.0), None);

    p.scroll_to(list, (0.0, 0.0));
    p.reader_bars(1.0).expect("crossed back");
    assert_eq!(bar_colour(&pictures), scrolled);
    p.clock(1516.);
    p.reader_bars(1.0).unwrap();
    assert_ne!(bar_colour(&pictures), scrolled);
    p.clock(2000.);
    p.reader_bars(1.0).unwrap();
    assert_eq!(bar_colour(&pictures), rest);
    assert!(!p.needs_animation_frame());
}

/// With "remove animations" on, a Material app's colour changes at once.
#[test]
fn with_reduced_motion_the_colour_changes_at_once() {
    let (mut p, pictures, list) = dark_barred();
    let rest = bar_colour(&pictures);
    let reduced = Device {
        reduced_motion: true,
        ..Device::phone()
    };
    assert!(p.set_device(&reduced).is_none());
    p.scroll_to(list, (0.0, 300.0));
    p.reader_bars(1.0).expect("crossed");
    assert_ne!(bar_colour(&pictures), rest);
    assert!(!p.needs_animation_frame());
}
