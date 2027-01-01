extension Observe {
  func testCaptureScroll() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let button = app.buttons["Tap"]
    XCTAssertTrue(button.waitForExistence(timeout: 10))
    button.tap()
    let log = app.staticTexts["log"]
    XCTAssertEqual(log.label, "down press")
    let second = app.buttons["second"].frame
    let at = CGPoint(x: second.midX, y: second.minY + 36)
    try touches([[(at, 0), (at, 0.1)]])
    XCTAssertEqual(log.label, "36/36 second 36/36")
    let start = CGPoint(x: at.x, y: at.y + 40)
    let end = CGPoint(x: at.x, y: at.y - 110)
    try touches([[(start, 0), (end, 0.4), (end, 0.6)]])
    try touches([[(at, 0), (at, 0.1)]])
    XCTAssertEqual(log.label, "36/36 third 36/36")
    app.staticTexts["Release"].tap()
    XCTAssertEqual(log.label, "down child up")
    app.staticTexts["Capture"].tap()
    XCTAssertEqual(log.label, "down up")
    let shift = app.buttons["shift"].frame
    let point = CGPoint(x: shift.midX, y: shift.midY)
    try touches([[(point, 0), (point, 0.1)]])
    XCTAssertEqual(log.label, "35/35 shift 25/25")
  }

  func testDownCapture() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let card = app.buttons["card"]
    XCTAssertTrue(card.waitForExistence(timeout: 10), app.debugDescription)
    let log = app.staticTexts["log"]
    for (index, expected) in [
      "card M I D P", "stop M P", "prevent M I D P", "off M I D", "plain M I",
      "scroll", "pass P", "blocked", "group", "move D", "inside D",
    ].enumerated() {
      let point = CGPoint(x: card.frame.midX, y: card.frame.midY + CGFloat(index * 50))
      try touches([[(point, 0), (point, 0.1)]])
      XCTAssertTrue(log.wait(for: \.label, toEqual: expected, timeout: 5), app.debugDescription)
    }
  }
}
