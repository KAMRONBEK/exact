import XCTest

final class Observe: XCTestCase {
  @MainActor func testIntersections() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = ["--url", "exact3:///"]
    app.launch()
    defer { app.terminate() }
    func expect(_ label: String) {
      XCTAssertTrue(app.staticTexts[label].waitForExistence(timeout: 15), app.debugDescription)
    }
    expect("Last 0")
    let low = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.34))
    let high = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.14))
    for _ in 0..<5 {
      if app.staticTexts["Last 39"].exists { break }
      low.press(forDuration: 0.05, thenDragTo: high, withVelocity: .fast, thenHoldForDuration: 0)
    }
    expect("Last 39")
    app.buttons["Open sheet"].tap()
    expect("Sheet outside true")
  }
}
