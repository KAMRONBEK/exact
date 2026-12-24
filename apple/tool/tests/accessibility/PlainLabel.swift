import XCTest

final class Observe: XCTestCase {
  func testStandaloneField() {
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    let name = app.textFields["Name"]
    guard name.waitForExistence(timeout: 5) else { return XCTFail(app.debugDescription) }
    let title = app.coordinate(withNormalizedOffset: .zero).withOffset(
      CGVector(dx: 20, dy: name.frame.minY - app.frame.minY - 8))
    title.tap()
    name.typeText("c")
    XCTAssertEqual(name.value as? String, "c")
  }
}
