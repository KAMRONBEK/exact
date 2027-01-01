import XCTest

final class Observe: XCTestCase {
  func testPanelCommands() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    if app.frame.width < 600 {
      app.buttons["Adaptive"].tap()
      let panel = app.staticTexts["Panel content"]
      XCTAssertTrue(panel.waitForExistence(timeout: 5))
      XCTAssertGreaterThan(panel.frame.minY, app.frame.height / 3)
      panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
        forDuration: 0.1,
        thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.95)))
      XCTAssertTrue(panel.waitForNonExistence(timeout: 5))
      XCTAssertTrue(app.staticTexts["Toggles closed>open open>closed"].waitForExistence(timeout: 5))
    }
    for (opener, commands) in [
      ("Start modal", ["To popover", "Hide switch"]),
      ("Switch", ["To modal", "Done"]),
      // UIKit dismisses the upper panel with the removed dialog below it.
      ("Lower", ["Upper", "Remove lower"]),
    ] {
      for name in [opener] + commands {
        let button = app.buttons[name]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "\(name) \(app.debugDescription)")
        button.tap()
      }
      let cycle = " closed>open open>closed"
      if opener != "Lower" {
        XCTAssertTrue(
          app.staticTexts["Opened close"].waitForExistence(timeout: 5),
          "\(opener) \(app.debugDescription)")
      }
      let expected = "Toggles" + cycle + (opener == "Lower" ? "" : cycle)
      XCTAssertTrue(
        app.staticTexts[expected].waitForExistence(timeout: 5),
        "\(opener) \(app.debugDescription)")
    }
    let modal = ["Close", "Request", "Script"]
    let popover = ["Hide", "Target", "Toggle", "Hide action", "Toggle action"]
    for opener in ["Popover", "Modal"] {
      let sheet = opener == "Modal"
      for (index, command) in ((sheet ? modal : popover) + ["Dismiss"]).enumerated() {
        app.buttons[opener].tap()
        let close = app.buttons["Close"]
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        if index == 0 {
          if !sheet { app.buttons["Show again"].tap() }
          for ignored in sheet ? popover : modal {
            app.buttons[ignored].tap()
            XCTAssertTrue(close.isHittable, "\(ignored) dismissed \(opener)")
          }
        }
        if command != "Dismiss" {
          app.buttons[command].tap()
        } else if sheet {
          let start = app.coordinate(withNormalizedOffset: .zero).withOffset(
            CGVector(dx: app.frame.width * 0.9, dy: close.frame.midY))
          start.press(
            forDuration: 0.1,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.95)))
        } else {
          app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
        }
        XCTAssertTrue(close.waitForNonExistence(timeout: 5), "\(command) left \(opener) open")
        let log =
          command == "Request" || command == "Dismiss" ? "Opened cancel close" : "Opened close"
        XCTAssertTrue(
          app.staticTexts[sheet ? log : "Opened"].waitForExistence(timeout: 5),
          "\(command) on \(opener) \(app.debugDescription)")
        let changes = "Toggles closed>open open>closed"
        XCTAssertTrue(
          app.staticTexts[changes].waitForExistence(timeout: 5),
          "\(command) on \(opener) \(app.debugDescription)")
      }
    }
  }
}
