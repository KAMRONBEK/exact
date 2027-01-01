//! `truncationchange` on the page of a window.
#![cfg(feature = "standard")]
mod support;
use exact_windows::Input;
use exact_windows_app::Standard;
use support::*;

type Display = exact_windows::Display<Standard>;

fn width(display: &mut Display, width: u32) {
    send(display, Input::Resize((width, 400), 96));
}

/// The example of the styles guide. Only DirectWrite limits the lines of a text.
#[cfg(windows)]
#[test]
fn seeded_the_guide_offers_the_full_text_only_while_it_is_cut() {
    let mut display = painted(
        r#"component App:
  state meaning = "The hard tissue that supports the body, protects its organs and lets the muscles move it."
  state cut = false
  state open = false
  action check(truncated: bool):
    cut = truncated
  action toggle:
    open = !open
  view:
    column gap=8 padding=16:
      if open:
        text meaning
        button "Show less" press=toggle
      else:
        text meaning line-clamp=2 truncationchange=check
        if cut:
          button "Show full meaning" press=toggle testId="more"
"#,
        96,
    );
    for (size, more) in [(200, true), (600, false), (200, true)] {
        width(&mut display, size);
        assert_eq!(display.host.find("more").is_some(), more, "{size}");
    }
    click(&mut display, "more");
    assert!(display.host.find("more").is_none());
}

const LOG: &str = r#"component App:
  state log = ""
  state words = "One"
  action cut(name: string, truncated: bool):
    log = `${log} ${name}${truncated ? "+" : "-"}`
  action more:
    words = "One two three four five six seven eight nine"
  view:
    column width="100%" height="100%":
      text log testId="log"
      button "More" press=more testId="more"
      BODY
"#;

#[test]
fn seeded_a_text_reports_once_and_after_each_change_of_the_answer() {
    let mut display = open(&LOG.replace(
        "BODY",
        r#"text words width="25%" height=48 flex-shrink=0 line-clamp=2 truncationchange=cut("t")"#,
    ));
    let log = |display: &Display| display.host.text("log").unwrap();
    assert_eq!(log(&display), " t-");
    show(&mut display);
    click(&mut display, "more");
    show(&mut display);
    assert_eq!(log(&display), " t- t+");
    width(&mut display, 1200);
    assert_eq!(log(&display), " t- t+ t-");
}

#[test]
fn seeded_rows_of_a_virtualized_list_report_for_themselves() {
    let display = open(&LOG.replace(
        "BODY",
        r#"list virtualized=true estimated-item-height=20 height=60 flex-shrink=0:
        for n in range(200) key=n:
          row height=20 flex-shrink=0:
            text (n % 2 == 0 ? "One two three four five six" : "One") width=60 white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=cut(`${n}`)"#,
    ));
    let log = display.host.text("log").unwrap();
    let told: Vec<_> = log.split_whitespace().collect();
    assert!(told.len() >= 3 && told.len() < 100, "{told:?}");
    assert_eq!(told[..3], ["0+", "1-", "2+"]);
}

/// More texts than the eight reports that one input can cause. Each action changes the page.
#[test]
fn every_text_reports_from_one_input() {
    let page = r#"component App:
  state log = ""
  state narrow = true
  action cut(n: number, truncated: bool):
    log = `${log} ${n}${truncated ? "+" : "-"}`
  action toggle:
    log = ""
    narrow = !narrow
  view:
    column width="100%" height="100%":
      text log testId="log"
      button "Toggle" press=toggle testId="toggle"
      for n in range(12) key=n:
        text "One two three" width=(narrow ? 40 : 200) white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=cut(n)
"#;
    let mut display = open(page);
    let all = |sign| (0..12).map(|n| format!(" {n}{sign}")).collect::<String>();
    let log = |display: &Display| display.host.text("log").unwrap();
    // No other input follows the one that changed the texts.
    assert_eq!(log(&display), all("+"));
    for sign in ["-", "+"] {
        let node = display.host.find("toggle").unwrap();
        display.host.press(node).unwrap();
        show(&mut display);
        assert_eq!(log(&display), all(sign));
    }
}

/// The first action gives the second text its room, so that one has nothing to say.
#[test]
fn a_text_hears_the_answer_of_the_page_that_an_earlier_action_made() {
    let display = open(
        r#"component App:
  state log = ""
  state wide = false
  action first(truncated: bool):
    wide = true
  action second(truncated: bool):
    log = `${log} ${truncated}`
  view:
    column width="100%" height="100%":
      text "One two three" width=40 white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=first
      text "One two three" width=(wide ? 200 : 40) white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=second
      text log testId="log"
"#,
    );
    assert_eq!(display.host.text("log").unwrap(), " false");
}

/// A button that makes its text narrower turns itself on and off. The window still answers.
#[test]
fn seeded_a_text_that_never_settles_does_not_hold_the_window() {
    let mut display = open(
        r#"component App:
  state cut = false
  action check(truncated: bool):
    cut = truncated
  view:
    text "One two three" width=(cut ? 390 : 40) white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=check testId="line"
"#,
    );
    show(&mut display);
    assert!(display.host.find("line").is_some());
}
