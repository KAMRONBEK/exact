import XCTest

final class Observe: XCTestCase {
  func testAnAlertReportsWhenItOpensAndCloses() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    let opened = "Log ask:closed>open"
    let closed = "close ask:open>closed"
    func press(_ name: String) {
      let button = app.buttons[name].firstMatch
      XCTAssertTrue(button.waitForExistence(timeout: 10), "\(name) \(app.debugDescription)")
      button.tap()
    }
    func expect(_ log: String, _ name: String) {
      let shown = app.staticTexts[log].waitForExistence(timeout: 10)
      print("Toggle \(name): \(app.staticTexts["log"].label)")
      XCTAssertTrue(shown, name)
    }
    press("Ask")
    press("Save")
    expect("\(opened) save \(closed)", "action")
    press("Ask")
    XCTAssertTrue(app.buttons["Save"].firstMatch.waitForExistence(timeout: 10))
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
    expect("\(opened) cancel \(closed)", "tap outside")
    press("Ask and close")
    expect("\(opened) \(closed)", "the page closes it")
    press("Ask")
    press("Save and go on")
    press("OK")
    expect("\(opened) next \(closed) saved:closed>open done saved:open>closed", "another alert")
    // UIKit shows an alert again to rename an action.
    press("Ask and rename")
    press("Save a copy")
    expect("\(opened) save \(closed)", "renamed")
    press("Ask again")
    press("Save again")
    expect("\(opened) \(closed) ask:closed>open save \(closed)", "shown again")
    let saved = "Log saved:closed>open"
    let done = "done saved:open>closed"
    press("Add action")
    press("Share")
    expect("\(saved) share \(done)", "added")
    press("Remove action")
    XCTAssertTrue(app.staticTexts["The note is saved."].waitForExistence(timeout: 10))
    XCTAssertFalse(app.buttons["Share"].exists)
    press("OK")
    expect("\(saved) \(done)", "removed")
    press("Rename action")
    press("Done")
    expect("\(saved) \(done)", "renamed in alert")
    press("Clear")
    press("Finish")
    expect("\(saved) \(done)", "page closes alert")
    press("Clear")
    press("Sort")
    press("Name")
    expect("Log sort:closed>open name sort:open>closed", "menu item")
    press("Clear")
    press("Sort")
    XCTAssertTrue(app.buttons["Name"].waitForExistence(timeout: 10))
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
    expect("Log sort:closed>open sort:open>closed", "beside the menu")
    press("Clear")
    press("Sort")
    press("Review")
    press("OK")
    expect(
      "Log sort:closed>open review saved:closed>open sort:open>closed \(done)", "menu opens alert")
    press("Clear")
    app.buttons["Hold"].press(forDuration: 1)
    press("Later")
    expect("Log held:closed>open later held:open>closed", "held menu")
  }
}
