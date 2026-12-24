import XCTest

final class Observe: XCTestCase {
  func testBackHistory() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }

    let library = app.staticTexts["Library visit 0 depth 1"]
    let open = app.buttons["Open deck"]
    let back = app.navigationBars.buttons.firstMatch
    func expectLibrary() {
      // The page can reappear while the departing bar still owns Back.
      let root = NSPredicate { _, _ in library.exists && !back.exists }
      wait(for: [expectation(for: root, evaluatedWith: app)], timeout: 10)
    }
    expectLibrary()
    let initial = open.frame.minY
    let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.62))
    let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.33))
    start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
    let scrolled = open.frame.minY
    XCTAssertLessThan(scrolled, initial - 100)
    open.tap()
    XCTAssertTrue(app.staticTexts["/deck/42 depth 2"].exists)
    app.buttons["Open card"].tap()
    XCTAssertTrue(app.staticTexts["Card depth 3"].exists)

    let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.005, dy: 0.5))
    let short = app.coordinate(withNormalizedOffset: CGVector(dx: 0.13, dy: 0.5))
    edge.press(forDuration: 0.05, thenDragTo: short, withVelocity: .slow, thenHoldForDuration: 0.3)
    XCTAssertTrue(app.staticTexts["Card depth 3"].exists)

    // Release at the leading edge. UIKit puts the first menu row over the button's centre.
    back.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5)).press(forDuration: 0.9)
    let choice = app.buttons["Library"]
    XCTAssertTrue(choice.isHittable)
    choice.tap()
    expectLibrary()
    XCTAssertEqual(open.frame.minY, scrolled, accuracy: 1)
    app.buttons["Other deck"].tap()
    XCTAssertTrue(app.staticTexts["/deck/73 depth 2"].exists)
    back.tap()
    expectLibrary()
  }
}
