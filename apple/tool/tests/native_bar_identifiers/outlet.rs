use super::{ui, Simulator};
use exact_apple_tool::build::{self, Options};
use std::fs;

const APP: &str = r#"routes nav:
  home "/" Home
  detail "/detail" Detail
  long "/long" Long
  plain "/plain" Plain

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow position="relative" width="100%" height="100%" display="flex" flex-direction="column":
      text "Before" testId="before" align-self="flex-start"
      outlet
      text "After" testId="after"
      text "Pinned" testId="pinned" position="absolute" right=0 bottom=0

component Home:
  view:
    column testId="home":
      text "Home starts"
      link "Open detail" href=path("detail")
      link "Open long" href=path("long")
      link "Open plain" href=path("plain")
      text "Home ends" testId="last"

component Detail:
  view:
    column testId="detail" padding-bottom=40 background-color="Canvas":
      text "Detail starts" testId="first"
      link "Open plain" href=path("plain")
      text "Detail ends" testId="last"

component Long:
  view:
    scroll testId="long" flex=1 min-height=0 background-color="Canvas":
      text "Long starts" testId="first"
      for row in range(60) key=row:
        text `Row ${row}`

component Plain:
  view:
    column testId="plain" navigationBar="none" background-color="Canvas":
      text "Plain starts" testId="first"
      link "Open detail" href=path("detail")
      text "Plain ends" testId="last"
"#;

const TEST: &str = r#"import XCTest

final class Observe: XCTestCase {
  @MainActor func testBesideThePage() {
    let sizes = ["UICTContentSizeCategoryL", "UICTContentSizeCategoryAccessibilityL"]
    defer { XCUIDevice.shared.orientation = .portrait }
    for (size, rtl) in [(sizes[0], "NO"), (sizes[1], "NO"), (sizes[0], "YES")] {
      let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
      app.launchArguments = [
        "-UIPreferredContentSizeCategoryName", size,
        "-AppleTextDirection", rtl, "-NSForceRightToLeftWritingDirection", rtl,
      ]
      app.launch()
      let text = { (name: String) in app.staticTexts[name] }
      let (before, after, pinned) = (text("before"), text("after"), text("pinned"))
      let bar = app.navigationBars.firstMatch
      // The bar's own frame reaches past the safe area in iOS 26.
      let back = bar.buttons.firstMatch
      let near = { (a: CGFloat, b: CGFloat) in abs(a - b) <= 1 }
      XCTAssertTrue(after.waitForExistence(timeout: 10), app.debugDescription)
      let home = (before.frame, after.frame, pinned.frame)

      func check(_ page: String, bar shown: Bool, end: CGFloat = 0, _ what: String) {
        let what = "\(page), \(what), \(size), right to left \(rtl)"
        let (first, last) = (text("\(page) starts"), text("\(page) ends"))
        XCTAssertTrue(first.waitForExistence(timeout: 10), what)
        settle({ bar.exists == shown }, "bar: \(what)")
        if shown {
          settle({ before.frame.minY >= back.frame.maxY - 1 }, "the bar covers the text: \(what)")
        } else {
          settle({ before.frame == home.0 }, "before: \(what)")
        }
        settle({ near(first.frame.minY, before.frame.maxY) }, "page: \(what)")
        settle({ near(after.frame.minY, last.frame.maxY + end) }, "after: \(what)")
      }
      func open(_ page: String) { app.links["Open \(page)"].firstMatch.tap() }

      check("Home", bar: false, "at first")
      open("detail")
      // A turned phone has a lower bar. The first text keeps its size and its place in the layout.
      for orientation in [UIDeviceOrientation.portrait, .landscapeLeft, .portrait] {
        XCUIDevice.shared.orientation = orientation
        settle(
          { (app.frame.width < app.frame.height) == (orientation == .portrait) }, "turn: \(size)")
        check("Detail", bar: true, end: 40, orientation == .portrait ? "upright" : "turned")
      }
      settle({ pinned.frame == home.2 }, "pinned over detail: \(size)")
      open("plain")
      check("Plain", bar: false, "from detail")
      settle({ pinned.frame == home.2 }, "pinned over plain: \(size)")
      // Detail is still below this page, so its link goes back to it.
      open("detail")
      check("Detail", bar: true, end: 40, "from plain")
      back.tap()
      check("Home", bar: false, "back from detail")
      settle(
        { before.frame == home.0 && after.frame == home.1 && pinned.frame == home.2 },
        "Back restores the opening frames: \(size)")
      app.terminate()

      app.launch()
      open("long")
      settle({ back.exists && before.frame.minY >= back.frame.maxY - 1 }, "before long: \(size)")
      settle({ near(after.frame.maxY, home.2.maxY) }, "after long: \(size)")
      let (row, list) = (text("Row 8"), after.frame)
      let start = row.frame.minY
      app.scrollViews["long"].swipeUp()
      settle({ !row.exists || row.frame.minY < start }, "scroll: \(size)")
      XCTAssertEqual(after.frame, list, "the text scrolled with the page: \(size)")
      back.tap()
      check("Home", bar: false, "back from long")
      app.terminate()
    }
  }

  @MainActor private func settle(_ ready: @escaping () -> Bool, _ what: String) {
    let arrival = XCTNSPredicateExpectation(
      predicate: NSPredicate { _, _ in ready() }, object: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [arrival], timeout: 5), .completed, what)
  }
}
"#;

/// A page starts below its navigation bar, and what the app draws around the outlet with it.
#[test]
#[ignore = "drives a linked release app on the iOS simulator"]
fn the_text_around_an_outlet_moves_with_the_page_below_the_bar() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = dir.path().join("app.contract");
    fs::write(&source, APP).map_err(|e| e.to_string())?;
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let app = build::build_app_core_from(options, "outlet-text", &source)?;
    let name = format!("outlet-text-{}", std::process::id());
    let mut device = Simulator::named_for_automation(&name)?;
    let test = TEST.replace("PRODUCT_IDENTIFIER", &app.identifier);
    let result = device
        .install(&app)
        .and_then(|_| ui::run_xctest(&device, "testBesideThePage", &test));
    let deleted = device.delete();
    result?;
    deleted
}
