import XCTest

final class Observe: XCTestCase {
  func testReturnKeepsEditing() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.skeleton.apple-alerts-core.release")
    app.launch()
    let open = app.buttons["discard"]
    let keep = app.alerts.buttons["Weiter bearbeiten"].firstMatch
    // Connect the simulated hardware keyboard before presenting the alert.
    app.typeKey("j", modifierFlags: [])
    open.tap()
    XCTAssertTrue(keep.isEnabled)
    // On the simulator, a newline sends hardware Return (HID 40). The
    // carriage return in XCUIKeyboardKey.return sends no press to UIKit.
    app.typeKey("\n", modifierFlags: [])
    guard keep.waitForNonExistence(timeout: 4) else {
      keep.tap()
      return XCTFail("Return left the enabled default open")
    }
    XCTAssertEqual(app.staticTexts["state"].label, "none|1")
    app.buttons["Disable action"].tap()
    open.tap()
    XCTAssertFalse(keep.isEnabled)
    app.typeKey("\n", modifierFlags: [])
    XCTAssertTrue(keep.exists)
    let delete = app.alerts.buttons["Delete"].firstMatch
    XCTAssertTrue(delete.isEnabled)
    delete.tap()
    XCTAssertTrue(delete.waitForNonExistence(timeout: 4))
    XCTAssertEqual(app.staticTexts["state"].label, "remove|2")
  }

  func testReturnChecksTheEditedName() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.skeleton.apple-alerts-core.release")
    for prompt in ["rename", "live"] {
      app.launch()
      app.typeKey("j", modifierFlags: [])
      app.buttons[prompt].tap()
      let field = app.alerts.textFields.firstMatch
      let save = app.alerts.buttons["Save"].firstMatch
      XCTAssertTrue(save.isEnabled)
      field.tap()
      field.typeText("1")
      XCTAssertEqual(field.value as? String, "A1")
      XCTAssertEqual(save.isEnabled, prompt == "rename")
      app.typeKey("\n", modifierFlags: [])
      guard save.exists, !save.isEnabled else {
        return XCTFail("Return must leave \(prompt) open with Save disabled")
      }
      field.typeText("2")
      XCTAssertEqual(save.isEnabled, prompt == "live")
      app.typeKey("\n", modifierFlags: [])
      XCTAssertTrue(save.waitForNonExistence(timeout: 4))
      XCTAssertEqual(app.staticTexts["saved"].label, "A12")
    }

    app.launch()
    app.typeKey("j", modifierFlags: [])
    app.buttons["submit"].tap()
    let done = app.alerts.buttons["Done"].firstMatch
    XCTAssertFalse(done.isEnabled)
    app.alerts.textFields.firstMatch.tap()
    app.typeKey("\n", modifierFlags: [])
    XCTAssertTrue(done.isEnabled)
  }
}
