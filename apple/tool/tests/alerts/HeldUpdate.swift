import XCTest

final class Observe: XCTestCase {
  func testHeldActionRunsBeforeTheAlertChanges() {
    for seed in ["control", "alert-update-ignores-press"] {
      let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
      app.launchArguments = ["--alerts-suite", "--held-update", "--applier-seed", seed]
      app.launch()
      app.buttons["Choose"].tap()
      let keep = app.alerts.buttons["Keep"].firstMatch
      XCTAssertTrue(keep.waitForExistence(timeout: 10))
      // The app renames the action when it has felt the finger for half a second.
      keep.press(forDuration: 3)
      let ran = app.staticTexts["keep|1"].waitForExistence(timeout: 4)
      print("Held \(seed): the action \(ran ? "ran" : "was lost")")
      XCTAssertEqual(ran, seed == "control", seed)
      if !ran { XCTAssertTrue(app.alerts.buttons["Keep both"].firstMatch.exists) }
      app.terminate()
    }
  }
}
