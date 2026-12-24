import XCTest

final class Observe: XCTestCase {
  func testMapCamera() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }

    XCTAssertTrue(app.staticTexts["Ready"].waitForExistence(timeout: 10))
    let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.8))
    start.press(forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: -130, dy: 0)))
    XCTAssertTrue(app.staticTexts["Panned"].waitForExistence(timeout: 10))
    app.buttons["Filter"].tap()
    XCTAssertTrue(app.buttons["Filtered"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Panned"].exists)
    // Of the 320 pt map, 34 pt sit under the home indicator. At zoom 12,
    // the 88 pt card leaves 198 pt (0.027°). Missing the inset gives 0.031°.
    app.buttons["Show store"].tap()
    XCTAssertTrue(app.staticTexts["Nearby"].waitForExistence(timeout: 10))
    app.buttons["Close"].tap()
    XCTAssertTrue(app.staticTexts["Panned"].waitForExistence(timeout: 10))
    app.buttons["Filtered"].tap()
    XCTAssertTrue(app.buttons["Filter"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Panned"].exists)
    app.buttons["Invalid center"].tap()
    let refusal = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'latitude'"))
    XCTAssertTrue(refusal.firstMatch.waitForExistence(timeout: 10))
    let price = app.descendants(matching: .any)["$249"]
    XCTAssertTrue(price.waitForExistence(timeout: 10))
    price.tap()
    XCTAssertTrue(app.staticTexts["flat"].waitForExistence(timeout: 10))
    app.buttons["Recenter"].tap()
    XCTAssertTrue(app.staticTexts["Ready"].waitForExistence(timeout: 10))
    app.buttons["Cross"].tap()
    XCTAssertTrue(app.staticTexts["Date line"].waitForExistence(timeout: 10))
  }
}
