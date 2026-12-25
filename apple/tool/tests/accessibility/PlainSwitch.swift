import XCTest

final class Observe: XCTestCase {
  func testPlainSwitch() {
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    guard app.switches["Wi-Fi"].waitForExistence(timeout: 5) else {
      return XCTFail(app.debugDescription)
    }
    // A label and a pressable row fit their switch exactly, so these taps fall outside them.
    for name in ["Wi-Fi", "Titled"] {
      let toggle = app.switches[name]
      // A label's title belongs to the switch's element.
      XCTAssertLessThan(toggle.frame.height, 40, "\(name) must be tight")
      let centre = toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      var on = false
      for dy: CGFloat in [0, -20, 20, -24, 24] {
        centre.withOffset(CGVector(dx: 0, dy: dy)).tap()
        if abs(dy) < 22 { on.toggle() }
        XCTAssertEqual(toggle.value as? String, on ? "1" : "0", "\(name) at \(dy)")
      }
    }
    // VoiceOver reads a row that presses as one button, so its switch has no element.
    let row = app.buttons["Row"]
    XCTAssertLessThan(row.frame.height, 40, "the row must be tight")
    let centre = row.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    var on = false
    for dy: CGFloat in [-20, 20, -24, 24] {
      centre.withOffset(CGVector(dx: 0, dy: dy)).tap()
      if abs(dy) < 22 { on.toggle() }
      XCTAssertTrue(
        app.staticTexts["Count 0, row \(on ? "on" : "off")"].waitForExistence(timeout: 5),
        "Row at \(dy)")
    }
  }
}
