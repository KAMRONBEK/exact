import XCTest

final class Observe: XCTestCase {
  @MainActor func testFullscreenShortcut() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    if #available(iOS 27, *) { XCUIDevice.shared.press(.home) }
    app.launch()
    defer { app.terminate() }

    func save(_ expected: String, line: UInt = #line) {
      app.typeKey("s", modifierFlags: [.command, .shift])
      let status = app.staticTexts.firstMatch
      XCTAssertTrue(
        status.label == expected || status.wait(for: \.label, toEqual: expected, timeout: 5),
        "Command-Shift-S expected \(expected), got \(status.label)", line: line)
    }

    func checkMenu(_ title: String, line: UInt = #line) {
      guard #available(iOS 27, *) else { return }
      let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
      let menu = system.statusBars.buttons["Shortcuts"]
      if !menu.exists { system.statusBars.staticTexts["Shortcuts"].tap() }
      menu.tap()
      let labels = system.collectionViews.buttons.allElementsBoundByIndex.map(\.label)
      let expected = if #available(iOS 27.3, *) { "\(title), , s" } else { title }
      XCTAssertEqual(labels.filter { $0.hasPrefix("Save ") }, [expected], "\(labels)", line: line)
      let outside = app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.65))
      outside.tap()
      if menu.exists { outside.tap() }
    }

    XCTAssertTrue(app.buttons["Edit"].waitForExistence(timeout: 10))
    // XCTest can lose the first chord on launch.
    app.typeKey("j", modifierFlags: .command)
    save("Home H")
    app.buttons["Edit"].tap()
    save("Editor HD")
    checkMenu("Save draft")
    // Only the covered page binds this chord. The next save would expose an extra H.
    app.typeKey("k", modifierFlags: [.command, .shift])
    app.buttons["Hide tools"].tap()
    save("Editor HDQ")
    checkMenu("Save quietly")
    app.buttons["Close"].tap()
    save("Home HDQH")
  }
}
