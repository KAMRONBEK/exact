import XCTest

final class Observe: XCTestCase {
  // Typing text detaches the simulated hardware keyboard between keys and drops focus.
  @MainActor private func send(_ usage: UIKeyboardHIDUsage, duration: Double = 0.09) throws {
    let device = XCUIDevice.shared
    let cls: AnyClass = try XCTUnwrap(NSClassFromString("XCDeviceEvent"))
    let create = NSSelectorFromString("deviceEventWithPage:usage:duration:")
    let send = NSSelectorFromString("performDeviceEvent:error:")
    typealias Make = @convention(c) (AnyClass, Selector, UInt32, UInt32, Double) -> AnyObject
    typealias Send =
      @convention(c) (XCUIDevice, Selector, AnyObject, UnsafeMutablePointer<NSError?>) -> Bool
    let make = try XCTUnwrap(class_getClassMethod(cls, create))
    let perform = try XCTUnwrap(class_getInstanceMethod(XCUIDevice.self, send))
    let event = unsafeBitCast(method_getImplementation(make), to: Make.self)(
      cls, create, 7, UInt32(usage.rawValue), duration)
    var error: NSError?
    let sent = unsafeBitCast(method_getImplementation(perform), to: Send.self)(
      device, send, event, &error)
    XCTAssertTrue(sent, error?.localizedDescription ?? "Could not send \(usage)")
  }

  @MainActor func testButtonKeys() throws {
    continueAfterFailure = false
    try checkButtons()

    let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
    settings.launch()
    for label in ["Accessibility", "Keyboards & Typing", "Full Keyboard Access"] {
      let title = settings.staticTexts[label].firstMatch
      XCTAssertTrue(title.waitForExistence(timeout: 10), settings.debugDescription)
      title.tap()
    }
    let toggle = settings.switches["FKAEnabledSwitch"]
    XCTAssertTrue(toggle.waitForExistence(timeout: 5))
    XCTAssertEqual(toggle.value as? String, "0")
    toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
    let enabled = NSPredicate(format: "identifier == 'FKAEnabledSwitch' AND value == '1'")
    XCTAssertTrue(settings.switches.matching(enabled).firstMatch.waitForExistence(timeout: 5))
    settings.terminate()
    print("ButtonKeys Full Keyboard Access on")
    try checkButtons()
  }

  @MainActor private func checkButtons() throws {
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    let status = app.staticTexts["status"]
    XCTAssertTrue(status.waitForExistence(timeout: 8), app.debugDescription)
    try send(.keyboardTab)

    func checkKeys(_ item: XCUIElement, _ space: String, _ enter: String? = nil) throws {
      for key in [UIKeyboardHIDUsage.keyboardSpacebar, .keyboardReturnOrEnter] {
        XCTAssertTrue(item.hasFocus, app.debugDescription)
        let mark = key == .keyboardSpacebar ? space : enter ?? space
        let before = status.label
        try send(key)
        // A later key must reach the page before we check that Space did nothing.
        if mark.isEmpty { try send(.keyboardZ) }
        let expected = before + (mark.isEmpty ? "Z" : mark)
        let changed = status.wait(for: \.label, toEqual: expected, timeout: 4)
        let name = key == .keyboardSpacebar ? "Space" : "Return"
        print("ButtonKeys", item.label, name, status.label)
        XCTAssertTrue(
          changed, "\(item.label) on \(name) expected \(expected), got \(status.label)")
      }
    }

    func check(
      _ letter: UIKeyboardHIDUsage, _ item: XCUIElement, _ space: String, _ enter: String? = nil
    ) throws {
      try send(letter)
      try checkKeys(item, space, enter)
    }

    try send(.keyboardP)
    let disabled = app.buttons["Disabled"]
    XCTAssertFalse(disabled.isEnabled)
    try send(.keyboardX)
    XCTAssertFalse(disabled.hasFocus)
    try checkKeys(app.buttons["Plain"], "P")
    try check(.keyboardR, app.buttons["Row"], "R")
    try check(.keyboardL, app.links["Detail"], "/detail")
    try check(.keyboardD, app.buttons["Drawn"], "D")
    let controls = app.descendants(matching: .any)
    try check(.keyboardC, controls["Check"], "C", "c")
    try check(.keyboardS, controls["Sound"], "S", "s")
    try check(.keyboardA, app.buttons["Choice"], "A")
    try check(.keyboardT, app.buttons["Page"], "T")
    try check(.keyboardM, app.buttons["More"], "+", "-")
    try check(.keyboardV, app.buttons["Intercept"], "V")
    try check(.keyboardY, app.buttons["Capture"], "V")
    for key in [UIKeyboardHIDUsage.keyboardSpacebar, .keyboardReturnOrEnter] {
      try send(.keyboardN)
      XCTAssertTrue(app.buttons["Move"].hasFocus)
      let before = status.label
      try send(key)
      XCTAssertTrue(app.buttons["Plain"].wait(for: \.hasFocus, toEqual: true, timeout: 4))
      try send(.keyboardZ)
      XCTAssertTrue(status.wait(for: \.label, toEqual: before + "MZ", timeout: 4))
    }
    try check(.keyboardB, app.links["Browse"], "", "B")
    try check(.keyboardU, app.links["Both"], "", "U/detail")
    try check(.keyboardH, app.links["Visit"], "/detail")
    try check(.keyboardJ, app.links["Visit row"], "/detail")
    try send(.keyboardP)
    XCTAssertTrue(app.buttons["Plain"].hasFocus, app.debugDescription)
    let prefix = status.label
    try send(.keypadEnter)
    XCTAssertTrue(status.wait(for: \.label, toEqual: prefix + "P", timeout: 4))
    for key in [UIKeyboardHIDUsage.keyboardSpacebar, .keyboardReturnOrEnter] {
      let before = status.label
      try send(key, duration: 1.2)
      XCTAssertEqual(status.label, before + "P")
    }
    for key in [UIKeyboardHIDUsage.keyboardSpacebar, .keyboardReturnOrEnter] {
      try send(.keyboardO)
      try send(key)
      let dismiss = app.buttons["Dismiss"]
      XCTAssertTrue(dismiss.waitForExistence(timeout: 5), app.debugDescription)
      dismiss.tap()
      XCTAssertTrue(dismiss.waitForNonExistence(timeout: 5))
    }
    try send(.keyboardK)
    XCTAssertTrue(app.buttons["Fallback"].waitForExistence(timeout: 5))
    try check(.keyboardE, app.buttons["Empty"], "S")
    try check(.keyboardP, app.buttons["Plain"], "P")
    try send(.keyboardF)
    let editor = app.textFields["Editor"]
    let log = status.label
    try send(.keyboardSpacebar)
    try send(.keyboardReturnOrEnter)
    XCTAssertEqual(editor.value as? String, " ")
    try send(.keyboardZ)
    XCTAssertTrue(status.wait(for: \.label, toEqual: log + "Z", timeout: 4), status.label)
  }
}
