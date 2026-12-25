import XCTest

final class Observe: XCTestCase {
  func testSelectedEntities() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let (a, b) = (app.buttons["A"], app.buttons["B"])
    XCTAssertTrue(a.waitForExistence(timeout: 10))
    func expect(_ keys: String, at offset: Int) {
      XCTAssertTrue(app.staticTexts["Selected [\(keys)]"].waitForExistence(timeout: 5), keys)
      app.buttons["Request"].tap()
      let answer = app.staticTexts["Answer \(offset) [\(keys)]"]
      XCTAssertTrue(answer.waitForExistence(timeout: 5), app.debugDescription)
    }
    expect("", at: 0)
    a.tap()
    b.tap()
    expect("A,B", at: 0)
    app.buttons["Away"].tap()
    XCTAssertTrue(a.waitForNonExistence(timeout: 5))
    expect("A,B", at: 3200)
    app.buttons["Top"].tap()
    XCTAssertTrue(a.waitForExistence(timeout: 5))
    a.tap()
    expect("B", at: 0)
  }
}
