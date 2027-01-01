use super::*;

#[test]
fn large_text_follows_the_window_even_with_a_pinned_root_font() {
    let plan = contract::compile(
        r#"type Screen = { accessibilityTextSize: bool, orientationType: string }
component App:
  resource screen = exactViewport() as shape Screen
  action pin:
    setRootFontSize(16)
  view:
    column:
      text (screen.accessibilityTextSize ? "Large" : "Standard")
      text screen.orientationType
      button "Pin" press=pin
"#,
    )
    .unwrap()
    .encode();
    let window = Viewport {
        width: 390.,
        height: 844.,
        font: 21.,
    };
    let mut session = Session::boot_with_inputs(
        &plan,
        1,
        window,
        Default::default(),
        crate::FixedMeasure,
        crate::BootInputs {
            screen_turn: 8,
            ..Default::default()
        },
    )
    .unwrap();
    let check = |session: &mut Session, expected: &str| {
        session.take_and_acknowledge_delta().unwrap();
        let texts = session.snapshot().tables().sides.texts;
        for label in [expected, "portrait-primary"] {
            assert!(texts.values().any(|(_, text)| text == label), "{texts:?}");
        }
    };
    check(&mut session, "Large");
    press(&mut session, 1);
    session.take_and_acknowledge_delta();
    for (bits, expected) in [(0, "Standard"), (8, "Large")] {
        session.set_screen_turn(bits);
        session.resize_window(window, Default::default(), 0., false, 2);
        check(&mut session, expected);
    }
}

/// Chrome on Android gives the same pairs for these rotations.
#[test]
fn a_resize_carries_the_position_of_the_screen() {
    let plan = contract::compile(
        r#"type Screen = { orientationType: string, orientationAngle: number, width: number, prefersReducedMotion: bool }
component App:
  resource v = exactViewport() as shape Screen
  view:
    text `${v.orientationType} ${v.orientationAngle} ${v.width} ${v.prefersReducedMotion}`
"#,
    )
    .unwrap();
    let mut session = open_with_kept(&Store::default(), &plan, None);
    session.take_and_acknowledge_delta().unwrap();
    // A phone, then a tablet that is naturally landscape. 90 to 270 is half a turn at one size.
    for (turn, width, expected) in [
        (1, 844., "landscape-primary 90 844"),
        (3, 844., "landscape-secondary 270 844"),
        (2, 390., "portrait-secondary 180 390"),
        (0, 390., "portrait-primary 0 390"),
        (4, 844., "landscape-primary 0 844"),
        (4 + 1, 390., "portrait-secondary 90 390"),
        (4 + 2, 844., "landscape-secondary 180 844"),
        (4 + 3, 390., "portrait-primary 270 390"),
    ] {
        let window = Viewport {
            width,
            height: 1234. - width,
            font: 16.,
        };
        // The position waits for the size of its window.
        session.set_screen_turn(turn);
        assert!(session.take_delta().is_none(), "{expected}");
        session.resize_window(window, Default::default(), 0., false, 0);
        let mut shows = |still: bool| {
            session.take_and_acknowledge_delta().unwrap();
            let texts = session.snapshot().tables().sides.texts;
            let expected = format!("{expected} {still}");
            assert!(texts.values().any(|(_, t)| *t == expected), "{texts:?}");
            assert!(session.take_delta().is_none(), "one commit for {expected}");
        };
        shows(false);
        assert!(session.set_reduced_motion(true, 0));
        session.take_and_acknowledge_delta().unwrap();
        assert!(session.set_reduced_motion(false, 0));
        session.take_and_acknowledge_delta().unwrap();
        session.resize_window(window, Default::default(), 0., false, 0);
        assert!(session.take_delta().is_none(), "the same window");
    }
    assert_eq!(session.last_error(), "");
}
