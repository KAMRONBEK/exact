import XCTest

final class Observe: XCTestCase {
  func testBarSpace() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let reading = app.staticTexts["reading"]

    func tap(_ names: String...) {
      for name in names { app.buttons[name].tap() }
    }
    func expect(_ text: String, _ step: String) {
      tap("Read")
      XCTAssertEqual(reading.label, text, step)
    }

    XCTAssertTrue(reading.waitForExistence(timeout: 10) || app.buttons["Read"].exists)
    expect("48/40 top left ", "first frame")
    tap("End")
    expect("48/40 end left ", "the end is above the bar")
    tap("Tall")
    expect("80/72 end left ", "a taller bar keeps the end")
    XCTAssertTrue(app.staticTexts["Row 39"].isHittable)
    tap("Own")
    expect("100/77 end left ", "the module's own insets")
    tap("Inset")
    expect("92/77 end left ", "insets from a prop")
    tap("Bar")
    expect("12/5 end left ", "no bar")
    tap("Bar", "Tall")
    expect("60/45 end left ", "the bar again")
    for _ in 0..<2 {
      tap("Switch")
      XCTAssertTrue(app.staticTexts["Line 0"].waitForExistence(timeout: 5))
      tap("Switch")
      XCTAssertTrue(app.buttons["Read"].waitForExistence(timeout: 5))
      tap("Read")
      XCTAssertTrue(reading.label.hasSuffix("left 12/5"), reading.label)
      XCTAssertTrue(reading.label.hasPrefix("60/45"), reading.label)
    }
    tap("Second")
    expect("48/40 top left 60/45", "a second table")
    tap("Second")
    tap("Read")
    XCTAssertTrue(reading.label.hasPrefix("60/45"), reading.label)
    tap("Replace")
    expect("48/40 top left 60/45", "a table that the module exchanged by itself")
    tap("Bar")
    expect("0/0 top left 60/45", "the second table without a bar")
    tap("Replace")
    tap("Read")
    XCTAssertTrue(reading.label.hasPrefix("12/5"), reading.label)
  }
}
