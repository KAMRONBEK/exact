import XCTest

final class Observe: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "BUNDLE")
  var day: XCUIElement { app.buttons["Day"].firstMatch }
  var clock: XCUIElement { app.buttons["Clock"].firstMatch }
  var wheel: XCUIElement { app.pickerWheels.firstMatch }

  func holds(_ values: String) {
    XCTAssertTrue(
      app.staticTexts["Values \(values)"].waitForExistence(timeout: 5), app.debugDescription)
  }
  func waitUntilClock(enabled: Bool) {
    let state = NSPredicate(format: "enabled == %@", NSNumber(value: enabled))
    wait(for: [expectation(for: state, evaluatedWith: clock)], timeout: 15)
  }
  func refuseTaps() {
    XCTAssertFalse(day.isEnabled || clock.isEnabled)
    day.tap()
    clock.tap()
    // A query waits for the app to settle after the taps.
    XCTAssertFalse(app.navigationBars["Day"].exists || wheel.exists, app.debugDescription)
  }

  func testReadonly() {
    continueAfterFailure = false
    app.launch()
    XCTAssertTrue(day.waitForExistence(timeout: 15), app.debugDescription)
    refuseTaps()
    holds("2026-03-04 10:00")

    app.buttons["Unlock"].tap()
    waitUntilClock(enabled: true)
    day.tap()
    XCTAssertTrue(app.navigationBars["Day"].waitForExistence(timeout: 5), app.debugDescription)
    app.descendants(matching: .any).matching(
      NSPredicate(format: "label CONTAINS 'March 12' OR label CONTAINS '12 March'")
    ).firstMatch.tap()
    holds("2026-03-12 10:00")

    // The time editor cannot open while the calendar is closing.
    XCTAssertTrue(app.navigationBars["Day"].waitForNonExistence(timeout: 5), app.debugDescription)
    clock.tap()
    XCTAssertTrue(wheel.waitForExistence(timeout: 5), app.debugDescription)
    wheel.adjust(toPickerWheelValue: "11")
    app.navigationBars["Clock"].buttons["Done"].tap()
    holds("2026-03-12 11:00")

    // The app locks both inputs one second after the time becomes 11:00.
    waitUntilClock(enabled: false)
    refuseTaps()
    holds("2026-03-12 11:00")
  }
}
