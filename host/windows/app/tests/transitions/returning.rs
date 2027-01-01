//! An element that comes back while its exit plays (LLP 1063 D4).
use super::*;

/// The two boxes of a page in which `CARD` stands at the same place as a row of a list.
fn page(card: &str, rule: &str) -> String {
    format!(
        r##"keyframes leave:
  {rule}
keyframes appear:
  from opacity=0
component App:
  state step = 0
  state log = ""
  state ended = 0
  action next:
    step = step + 1
  action nextThen:
    step = step + 1
    motion("box", then=count)
  action count:
    ended = ended + 1
  action go:
    log = `${{log}}hit `
  view:
    column width=400 height=400 background-color="white":
      column width=300 height=250 position="relative":
        {card}
      button press=next testId="next" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      button press=nextThen testId="then" position="absolute" top=300 left=50 width=40 height=20:
        text "x"
      text log testId="log" position="absolute" top=340
      text `${{ended}}` testId="ended" position="absolute" top=360
"##
    )
}

const ALL: &str = r#"to opacity=0 translate="100px 50%" scale=0.5 rotate="90deg""#;

fn card(style: &str) -> String {
    format!(
        r##"if step % 2 == 0:
          button id="box" aria-label="Box" press=go position="absolute" left=60 top=50 width=80 height=40 background-color="#ff0000" {style}"##
    )
}

/// The pixels in which the boxes can show.
fn picture(window: &Window) -> Vec<u32> {
    let rows = (0..250).flat_map(|y| (0..300).map(move |x| (x, y)));
    rows.map(|(x, y)| pixel(&window.display, x, y)).collect()
}

/// Whether two pictures are the same up to the rounding of each channel.
fn same(a: &[u32], b: &[u32]) -> bool {
    let near = |(a, b): (&u32, &u32)| {
        let near = |(a, b): (u8, u8)| a.abs_diff(b) <= 2;
        a.to_be_bytes().into_iter().zip(b.to_be_bytes()).all(near)
    };
    a.iter().zip(b).all(near)
}

#[test]
fn an_element_that_returns_goes_on_from_what_its_exit_shows() {
    for rule in [
        ALL,
        r#"to opacity=0.2 transform="translateX(100px) skewX(20deg)""#,
        r##"to background-color="#0000ff""##,
    ] {
        let mut window = Window::open(&page(
            &card(r#"-exact-exit-animation="leave 1s linear both""#),
            rule,
        ));
        let rest = picture(&window);
        window.click("next");
        window.wait(200.);
        let fifth = picture(&window);
        window.wait(200.);
        let shown = picture(&window);
        assert!(!same(&shown, &rest) && !same(&shown, &fifth));
        window.click("next");
        assert!(same(&picture(&window), &shown), "it jumped, or shows twice");
        window.wait(200.);
        assert!(same(&picture(&window), &fifth), "it did not turn around");
        // It leaves again on the way, for a moment.
        window.click("next");
        window.click("next");
        assert!(same(&picture(&window), &fifth));
        window.wait(200.);
        assert!(same(&picture(&window), &rest));
        assert_eq!(window.due(), None);
        window.press(100, 70);
        assert_eq!(window.text("log"), "hit ");
    }
}

#[test]
fn a_quick_double_toggle_never_shows_two() {
    let exit = r#"opacity=0.5 -exact-exit-animation="leave 1s linear both""#;
    let mut window = Window::open(&page(&card(exit), ALL));
    let rest = picture(&window);
    window.click("next");
    window.click("next");
    for _ in 0..3 {
        assert!(same(&picture(&window), &rest));
        window.wait(100.);
    }
    assert_eq!(window.due(), None);
}

#[test]
fn an_element_that_returns_after_its_exit_enters_afresh() {
    let exit = r#"-exact-exit-animation="leave 1s linear both""#;
    let mut window = Window::open(&page(&card(exit), ALL));
    let rest = picture(&window);
    window.click("next");
    window.wait(990.);
    // The exit ends between the press and the release that brings the element back.
    let (x, y) = support::middle(&window.display, "next");
    send(&mut window.display, MouseDown(x, y, NONE));
    window.now.set(window.now.get() + 20.);
    send(&mut window.display, MouseUp(x, y, NONE));
    assert!(same(&picture(&window), &rest));
    assert_eq!(window.due(), None);
}

#[test]
fn a_returning_row_finds_its_own_exit_and_a_reused_number_stays_still() {
    // The second row can take the number of the first, and the text has a number of its own.
    let rows = r##"if step != 1:
          box position="absolute" left=60 top=150 width=40 height=20 background-color="black" -exact-exit-animation="leave 1s linear both"
        for name in (step == 0 ? ["a", "c"] : step == 1 ? ["b", "c"] : ["b", "c", "a"]) key=name:
          box position="absolute" left=60 top=(name == "a" ? 10 : name == "b" ? 50 : 90) width=40 height=20 background-color=(name == "a" ? "#ff0000" : "#0000ff") -exact-exit-animation="leave 1s linear both""##;
    let mut window = Window::open(&page(rows, r#"to translate="100px 0""#));
    let blue = |window: &Window| [55, 95].map(|y| window.row(y, |c| c == 0xff));
    let moved = |window: &Window| {
        let red = window.row(15, |c| c == RED);
        [red, window.row(155, |c| c == 0)]
    };
    window.click("next");
    window.wait(400.);
    assert_eq!(moved(&window), [Some([100, 139]); 2]);
    assert_eq!(blue(&window), [Some([60, 99]); 2]);
    window.click("next");
    for (wait, left) in [(0., 100), (200., 80), (200., 60)] {
        window.wait(wait);
        assert_eq!(moved(&window), [Some([left, left + 39]); 2]);
        assert_eq!(blue(&window), [Some([60, 99]); 2]);
    }
    assert_eq!(window.due(), None);
}

#[test]
fn a_row_of_a_list_goes_on_from_its_own_exit() {
    let rows = r##"list width=300 height=200:
          for name in (step == 1 ? ["b", "c"] : ["b", "c", "a"]) key=name:
            box width=40 height=20 background-color=(name == "a" ? "#ff0000" : "#0000ff") -exact-exit-animation="leave 1s linear both""##;
    let mut window = Window::open(&page(rows, r#"to translate="100px 0""#));
    window.click("next");
    window.wait(400.);
    window.click("next");
    for (wait, left) in [(0., 40), (200., 20), (200., 0)] {
        window.wait(wait);
        assert_eq!(window.row(50, |c| c == RED), Some([left, left + 39]));
    }
}

#[test]
fn an_entrance_starts_at_the_look_of_the_exit() {
    let style = r#"animation="appear 500ms linear both" -exact-exit-animation="leave 1s linear""#;
    let mut window = Window::open(&page(&card(style), "to opacity=0"));
    let green = |window: &Window| pixel(&window.display, 100, 70) >> 8 & 255;
    window.wait(500.);
    assert_eq!(green(&window), 0);
    window.click("next");
    window.wait(400.);
    window.click("next");
    for (wait, opacity) in [(0., 0.6), (250., 0.8), (250., 1.)] {
        window.wait(wait);
        assert!((f64::from(green(&window)) - 255. * (1. - opacity)).abs() < 3.);
    }
}

#[test]
fn an_interrupted_exit_never_runs_the_action_that_awaits_it() {
    let exit = r#"-exact-exit-animation="leave 1s linear both""#;
    let mut window = Window::open(&page(&card(exit), ALL));
    window.click("then");
    window.wait(400.);
    window.click("next");
    window.wait(2000.);
    assert_eq!(window.text("ended"), "0");
    // An action can await the way back.
    window.click("next");
    window.wait(400.);
    window.click("then");
    window.wait(390.);
    assert_eq!(window.text("ended"), "0");
    window.wait(10.);
    assert_eq!(window.text("ended"), "1");
    // With animations off it is there at once.
    window.display.reduce_motion(false, false).unwrap();
    let rest = picture(&window);
    window.click("next");
    window.wait(400.);
    window.display.reduce_motion(true, false).unwrap();
    window.click("next");
    assert!(same(&picture(&window), &rest));
}
