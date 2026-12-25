import XCTest

final class Observe: XCTestCase {
  @MainActor private func expect(_ element: XCUIElement, present: Bool = true) {
    let deadline = Date().addingTimeInterval(20)
    while element.exists != present && Date() < deadline {
      RunLoop.main.run(until: Date().addingTimeInterval(0.08))
    }
    XCTAssertEqual(element.exists, present)
  }

  @MainActor func testReceiveLink() throws {
    continueAfterFailure = false
    let sender = XCUIApplication(bundleIdentifier: "com.example.sender")
    let reader = XCUIApplication(bundleIdentifier: "com.example.reader")
    let send = sender.buttons["Share score"].firstMatch
    let target = sender.cells["Reader"].firstMatch
    sender.launch()
    expect(send)
    send.tap()
    expect(sender.cells["League"].firstMatch)
    XCTAssertFalse(target.exists, "an app that takes no text")
    sender.launch()
    let link = sender.buttons["Share link"].firstMatch
    expect(link)
    link.tap()
    expect(target)
    target.tap()
    expect(target, present: false)
    XCTAssertEqual(sender.state, .runningForeground)
    reader.launch()
    expect(reader.staticTexts["https://example.org/a+b?x=1&y=%26z#part-2"].firstMatch)
    reader.launch()
    expect(reader.staticTexts["Home"].firstMatch)
  }

  @MainActor func testReceiveText() throws {
    continueAfterFailure = false
    let sender = XCUIApplication(bundleIdentifier: "com.example.sender")
    let league = XCUIApplication(bundleIdentifier: "com.example.league")
    let target = sender.cells["League"].firstMatch
    for (button, title, line) in [
      ("Share invalid", "Can't accept share", "That isn't a puzzle result."),
      ("Share practice", "✓", "Practice time: 39 seconds"),
    ] {
      sender.launch()
      let source = sender.buttons[button].firstMatch
      expect(source)
      source.tap()
      expect(target)
      target.tap()
      expect(sender.staticTexts[title].firstMatch)
      let result = sender.staticTexts[line].firstMatch
      expect(result)
      sender.buttons["OK"].firstMatch.tap()
      expect(result, present: false)
      if button == "Share practice" { expect(target, present: false) }
      XCTAssertEqual(sender.state, .runningForeground)
      XCTAssertEqual(league.state, .notRunning)
    }
    let score = "Puzzle 0:39 + 5% & #place café"
    for (index, (button, draft)) in [
      ("Share score", score), ("Share score", score), ("Throw", "Throw"),
      ("Multiline", "Multiline"), ("Oversized", "Oversized"), ("Timeout", "Timeout"),
    ].enumerated() {
      let send = sender.buttons[button].firstMatch
      sender.launch()
      expect(send)
      send.tap()
      expect(target)
      let start = ContinuousClock.now
      target.tap()
      expect(target, present: false)
      if button == "Timeout" {
        XCTAssertGreaterThanOrEqual(start.duration(to: .now), .seconds(9))
      }
      XCTAssertEqual(sender.state, .runningForeground)
      if index == 0 {
        XCTAssertEqual(league.state, .notRunning)
        league.launch()
      } else {
        league.activate()
      }
      expect(league.staticTexts[draft].firstMatch)
      league.launch()
      expect(league.staticTexts["Home"].firstMatch)
    }
  }
}
