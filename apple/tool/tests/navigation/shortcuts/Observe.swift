import XCTest

final class Observe: XCTestCase {
  @MainActor func testFullscreenKeys() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    // In portrait, the Format menu that follows a text edit pushes Study into the bar's
    // overflow menu.
    XCUIDevice.shared.orientation = .landscapeLeft
    defer { XCUIDevice.shared.orientation = .portrait }
    if #available(iOS 27, *) { XCUIDevice.shared.press(.home) }
    app.launch()
    let count = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Count '"))
      .firstMatch
    app.buttons["Study"].tap()
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    XCTAssertEqual(count.label, "Count 1 Home 0")
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    XCTAssertEqual(count.label, "Count 2 Home 0")
    app.buttons["Help"].tap()
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    app.alerts.buttons["Done"].tap()
    XCTAssertEqual(count.label, "Count 2 Home 0")
    app.buttons["Edit"].tap()
    let answer = app.textFields["Answer"]
    answer.tap()
    answer.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    XCTAssertEqual(count.label, "Count 2 Home 0")
    app.buttons["Close"].tap()
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    app.buttons["Study"].tap()
    XCTAssertEqual(count.label, "Count 2 Home 1")
    if #available(iOS 27, *) {
      let rows = menu("Study", afterGo: true)
      XCTAssertEqual(rows.map(\.label), [keyed("Close", "k")])
      rows.first?.tap()
      XCTAssertTrue(app.buttons["Reveal"].exists)
    } else {
      app.buttons["Close"].tap()
    }
  }

  @MainActor func testFocusedShortcuts() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    if #available(iOS 27, *) { XCUIDevice.shared.press(.home) }
    app.launch()
    XCTAssertTrue(app.navigationBars.buttons["Share"].exists)
    app.textFields["Editor"].tap()
    let status = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Share '"))
      .firstMatch
    func press(_ expected: String, _ message: String) {
      app.typeKey("s", modifierFlags: [.command, .shift])
      XCTAssertEqual(status.label, expected, message)
    }
    func checkMenu(_ expected: [String], activate: Bool = false) {
      guard #available(iOS 27, *) else { return }
      let matches = menu("Shortcuts").filter { row in
        ["Share", "Body", "Popup"].contains(row.label.components(separatedBy: ",")[0])
      }
      XCTAssertEqual(matches.map(\.label), expected)
      if activate, let row = matches.first {
        row.tap()
        return
      }
      dismissMenu(app)
    }
    press("Share 1 Body 0 Field 1", "missing header key command")
    if #available(iOS 27, *) {
      checkMenu([keyed("Share", "s")], activate: true)
      XCTAssertEqual(status.label, "Share 2 Body 0 Field 1")
    }
    app.buttons["Use body"].tap()
    checkMenu([keyed("Body", "s")])
    press("Share 0 Body 1 Field 2", "missing body key command")
    checkMenu([])
    press("Share 0 Body 1 Field 3", "disabled command fired")
    if #available(iOS 27, *) {
      app.buttons["Open sheet"].tap()
      XCTAssertTrue(app.buttons["Popup"].exists)
      // Find Next owns Command-G. It must leave the other menu shortcuts available.
      checkMenu([keyed("Popup", "p")], activate: true)
      let actions = menu("File").filter {
        ["Start", "Finish", "Another deck", "Dismiss"].contains(
          $0.label.components(separatedBy: ",")[0])
      }
      XCTAssertEqual(actions.map(\.label), [keyed("Dismiss", "j")])
      actions.first?.tap()
      XCTAssertFalse(app.buttons["Popup"].exists)
      XCTAssertEqual(status.label, "Share 1 Body 1 Field 3")
      checkMenu([])
    }
  }

  // From iOS 27.3, SpringBoard appends the key to the label of a row that shows its shortcut.
  private func keyed(_ label: String, _ key: String) -> String {
    if #available(iOS 27.3, *) { "\(label), , \(key)" } else { label }
  }

  @MainActor private func menu(_ title: String, afterGo: Bool = false) -> [XCUIElement] {
    let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    if !system.statusBars.buttons["File"].exists {
      system.statusBars.staticTexts["Shortcuts"].tap()
    }
    let titles = system.statusBars.buttons.allElementsBoundByIndex.map(\.label)
    if afterGo {
      XCTAssertEqual(
        titles.filter { ["View", "Go", "Study Tools", "Study"].contains($0) },
        ["View", "Go", "Study Tools", "Study"])
    }
    if title == "Study Tools" {
      XCTAssertEqual(titles.filter { $0.hasPrefix("Study") }, ["Study", "Study Tools"])
    }
    system.statusBars.buttons[title].tap()
    let rows = system.collectionViews.buttons.allElementsBoundByIndex
    XCTAssertFalse(rows.isEmpty, title)
    return rows
  }

  @MainActor private func dismissMenu(_ app: XCUIApplication) {
    let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    let outside = app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.65))
    outside.tap()
    if system.statusBars.buttons["Shortcuts"].exists { outside.tap() }
  }

  @MainActor func testPlacedCommands() {
    guard #available(iOS 27, *) else { return }
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    XCUIDevice.shared.press(.home)
    app.launch()
    func choose(_ title: String, _ command: String, enabled: Bool = false) {
      let rows = menu(title)
      if title == "Study" {
        XCTAssertEqual(rows.map(\.label), ["Reveal", keyed("Grade", "k"), "Undo"])
        if rows.count == 3 {
          XCTAssertEqual(rows[1].isEnabled, enabled)
          XCTAssertEqual(rows[1].frame.minY, rows[0].frame.maxY, accuracy: 1)
          XCTAssertGreaterThan(rows[2].frame.minY, rows[1].frame.maxY, "missing separator")
        }
      }
      let row = rows.first { $0.label == command }
      XCTAssertNotNil(row, "\(rows.map(\.label))")
      row?.tap()
    }
    choose("Study", "Reveal")
    XCTAssertTrue(app.staticTexts["Reveals 1"].exists)
    // Only the first window puts a separator before Grade and asks for Command-G.
    app.buttons["Use body"].tap()
    choose("File", "Another deck")
    XCTAssertTrue(app.staticTexts["Reveals 0"].waitForExistence(timeout: 10))
    // SpringBoard shows the app menu in the status bar on activation.
    XCUIDevice.shared.press(.home)
    app.activate()
    choose("Study", "Reveal")
    choose("Study", "Reveal", enabled: true)
    XCTAssertTrue(app.staticTexts["Reveals 2"].exists)
    app.typeKey("k", modifierFlags: [.command, .shift])
    XCTAssertTrue(app.staticTexts["Grades 1"].exists)
    app.typeKey("w", modifierFlags: .command)
    XCUIDevice.shared.press(.home)
    app.activate()
    XCTAssertTrue(app.staticTexts["Reveals 1"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Grades 0"].exists)
    let first = menu("Study")
    XCTAssertEqual(first.map(\.label), ["Reveal", "Grade"])
    if first.count == 2 { XCTAssertGreaterThan(first[1].frame.minY, first[0].frame.maxY) }
    first.first?.tap()
    choose("Study Tools", "Reset cards")
    XCTAssertTrue(app.staticTexts["Reveals 0"].exists)
  }

  @MainActor func testSharedShortcut() {
    guard #available(iOS 27, *) else { return }
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    XCUIDevice.shared.press(.home)
    app.launch()
    XCTAssertTrue(app.navigationBars.buttons["Start"].exists)
    func check(_ first: Bool) {
      let rows = menu("File").filter { $0.label.hasPrefix("Start") || $0.label.hasPrefix("Finish") }
      XCTAssertEqual(
        rows.map(\.label),
        first ? [keyed("Start", "j"), "Finish"] : ["Start", keyed("Finish", "j")])
      XCTAssertEqual(rows.map(\.isEnabled), [first, !first])
      dismissMenu(app)
    }
    check(true)
    app.typeKey("j", modifierFlags: [.command, .shift])
    check(false)
    app.typeKey("j", modifierFlags: [.command, .shift])
    XCTAssertTrue(app.staticTexts["Grades 1"].exists)
    check(true)
  }

  @MainActor func testGradeByKey() { checkGrade(keyboard: true) }
  @MainActor func testGradeByMenu() { checkGrade(keyboard: false) }

  @MainActor private func checkGrade(keyboard: Bool) {
    guard #available(iOS 27, *) else { return }
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    XCUIDevice.shared.press(.home)
    app.launch()
    let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    func dismiss() {
      let outside = app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.7))
      outside.tap()
      if system.statusBars.buttons["Shortcuts"].exists { outside.tap() }
    }
    func grade(_ enabled: Bool, count: Int) {
      let rows = menu("Study")
      XCTAssertEqual(rows.map(\.label), ["Reveal", keyed("Grade", "k"), "Undo"])
      guard rows.count == 3 else { return }
      XCTAssertEqual(rows[1].isEnabled, enabled)
      if keyboard {
        dismiss()
        app.typeKey("k", modifierFlags: [.command, .shift])
      } else {
        rows[1].tap()
        if !enabled && system.statusBars.buttons["Shortcuts"].exists { dismiss() }
      }
      XCTAssertTrue(app.staticTexts["Grades \(count)"].exists)
    }
    grade(false, count: 0)
    app.buttons["Reveal"].tap()
    let answer = menu("Study Tools").last
    XCTAssertEqual(answer?.label, "Hide answer")
    XCTAssertEqual(answer?.isSelected, true)
    dismiss()
    let commands = menu("Shortcuts")
    XCTAssertFalse(commands.contains { $0.label.hasPrefix("Grade") })
    let names = commands.map(\.label)
    let beforeHide = names.prefix { !$0.hasPrefix("Hide ") }
    XCTAssertEqual(
      beforeHide.filter { ["Use body", "Study"].contains($0) }, ["Use body", "Study"])
    dismiss()
    grade(true, count: 1)
    grade(false, count: 1)
    guard keyboard else { return }
    app.buttons["Reveal"].tap()
    app.typeKey("l", modifierFlags: [.command, .shift])
    XCTAssertTrue(app.staticTexts["Grades 2"].exists)
    app.buttons["Open sheet"].tap()
    XCTAssertTrue(app.buttons["Popup"].exists)
    app.typeKey("j", modifierFlags: [.command, .shift])
    XCTAssertFalse(app.buttons["Popup"].exists)
    app.typeKey("j", modifierFlags: [.command, .shift])
    XCTAssertTrue(app.staticTexts["Reveals 3"].exists)
    // Replace the owner with a button that requests Find Next's key.
    app.buttons["Use body"].tap()
    app.buttons["Reveal"].tap()
    app.typeKey("k", modifierFlags: [.command, .shift])
    menu("Edit").first { $0.label == "Find" }?.tap()
    XCTAssertTrue(system.collectionViews.buttons[keyed("Find Next", "g")].exists)
    dismiss()
    app.typeKey("g", modifierFlags: .command)
    XCTAssertTrue(app.staticTexts["Grades 2"].exists)
    let reserved = menu("Study")
    XCTAssertEqual(reserved.map(\.label), ["Reveal", "Grade"])
    reserved.last?.tap()
    XCTAssertTrue(app.staticTexts["Grades 3"].exists)
  }
}
