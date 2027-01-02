//! `opacity` and `scale` in `:active`, with and without a `transition`.
use super::*;

/// A black square of 100 pixels in a button, on white.
fn held(style: &str) -> Window {
    Window::open(&format!(
        r##"component App:
  state n = 0
  action go:
    n = n + 1
  view:
    column width=400 height=400 background-color="white":
      button press=go aria-label="Go" appearance="none" border="none" padding=0 position="absolute" left=100 top=100 width=100 height=100 {style}:
        :active:
          opacity=0.5
          scale=0.5
        box width=100 height=100 background-color="black"
      text `${{n}}` testId="presses"
"##
    ))
}

/// The release of a quick click waits while the window draws the pressed button.
#[test]
fn a_quick_click_on_a_button_that_shrinks_presses_it() {
    for style in ["", r#"transition="scale 100ms""#] {
        let mut window = held(style);
        let targets = window.display.targets();
        let messages = [MouseDown(102, 150, NONE), MouseUp(102, 150, NONE)];
        for message in messages.map(|input| targets.capture(input)) {
            let delivered = window.display.deliver(message, |frame, _| Ok(frame));
            assert!(delivered.unwrap());
        }
        assert_eq!(window.text("presses"), "1", "{style}");
    }
}

#[test]
fn a_held_button_fades_and_shrinks() {
    let dark = |c: u32| c & 255 < 200;
    let mut window = held("");
    assert_eq!(window.row(150, dark), Some([100, 199]));
    send(&mut window.display, MouseDown(150, 150, NONE));
    assert_eq!(window.row(150, dark), Some([125, 174]));
    let gray = pixel(&window.display, 150, 150) & 255;
    assert!((126..=129).contains(&gray), "{gray}");
    send(&mut window.display, MouseUp(150, 150, NONE));
    assert_eq!(window.row(150, |c| c == 0), Some([100, 199]));
    // A drag away ends the state too.
    send(&mut window.display, MouseDown(150, 150, NONE));
    send(&mut window.display, Cancel);
    assert_eq!(window.row(150, |c| c == 0), Some([100, 199]));
}

#[test]
fn a_held_button_plays_its_transition() {
    let mut window = held(r#"transition="opacity 100ms linear, scale 100ms linear""#);
    send(&mut window.display, MouseDown(150, 150, NONE));
    window.wait(50.);
    let gray = pixel(&window.display, 150, 150) & 255;
    assert!((60..=68).contains(&gray), "{gray}");
    window.wait(50.);
    assert_eq!(window.row(150, |c| c & 255 < 200), Some([125, 174]));
    assert_eq!(window.due(), None);
}

/// Opacity alone also fades what is in the box, and the box keeps its place.
#[test]
fn a_held_button_can_only_fade() {
    let page = r##"component App:
  state n = 0
  action go:
    n = n + 1
  view:
    column width=400 height=400 background-color="white":
      button press=go aria-label="Go" appearance="none" border="none" padding=0 position="absolute" left=100 top=100 width=100 height=100:
        :active:
          opacity=0.5
        box width=100 height=100 background-color="black"
"##;
    let mut display = open(page);
    send(&mut display, MouseDown(150, 150, NONE));
    let gray = pixel(&display, 150, 150) & 255;
    assert!((126..=129).contains(&gray), "{gray}");
    send(&mut display, MouseUp(150, 150, NONE));
    assert_eq!(pixel(&display, 150, 150), 0);
}
