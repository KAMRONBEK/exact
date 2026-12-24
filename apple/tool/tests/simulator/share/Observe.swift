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
    let send = sender.buttons["Share score"].firstMatch
    let target = sender.cells["League"].firstMatch
    let score = league.staticTexts["Puzzle 0:39 + 5% & #place café"].firstMatch
    for cold in [true, false] {
      sender.launch()
      expect(send)
      send.tap()
      expect(target)
      target.tap()
      expect(target, present: false)
      XCTAssertEqual(sender.state, .runningForeground)
      if cold {
        XCTAssertEqual(league.state, .notRunning)
        league.launch()
      } else {
        league.activate()
      }
      expect(score)
      league.launch()
      expect(league.staticTexts["Home"].firstMatch)
    }
  }
}
