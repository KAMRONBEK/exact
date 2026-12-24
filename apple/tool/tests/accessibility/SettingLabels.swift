import XCTest

final class Observe: XCTestCase {
  func testSettingLabels() {
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    app.buttons["settings-tab"].tap()
    let toggle = app.switches["Reminders"]
    guard toggle.waitForExistence(timeout: 5) else { return XCTFail(app.debugDescription) }
    func title(_ element: XCUIElement, _ x: CGFloat) -> XCUICoordinate {
      app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: x, dy: element.frame.midY - app.frame.minY))
    }
    for (index, target) in [
      title(toggle, 60), title(toggle, app.frame.midX), title(toggle, toggle.frame.midX),
    ].enumerated() {
      target.tap()
      XCTAssertEqual(toggle.value as? String, index == 1 ? "0" : "1")
    }
    let menu = app.buttons["Frequency"]
    guard menu.exists else { return XCTFail(app.debugDescription) }
    title(menu, 60).tap()
    app.buttons["Weekly"].tap()
    app.links["details"].tap()
    XCTAssertTrue(
      app.staticTexts["Reminders on"].waitForExistence(timeout: 5), app.debugDescription)
    XCTAssertTrue(app.staticTexts["weekly"].exists)
  }
}
