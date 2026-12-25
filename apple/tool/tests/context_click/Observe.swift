import XCTest

final class Observe: XCTestCase {
  func testContextClicks() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    let record = app.staticTexts["record"]
    XCTAssertTrue(record.waitForExistence(timeout: 10))
    var count = 0
    func shows(_ text: String, _ label: String = "record") {
      let found = app.staticTexts[label].wait(for: \.label, toEqual: text, timeout: 3)
      XCTAssertTrue(found, "\(app.staticTexts[label].label), not \(text)")
    }
    func hold(_ element: XCUIElement, _ name: String?) {
      element.press(forDuration: 1)
      if name != nil { count += 1 }
      shows(name.map { "\(count) \($0) -1 0 touch true true" } ?? record.label)
    }
    func find(_ id: String) -> XCUIElement { app.descendants(matching: .any)[id].firstMatch }
    hold(find("text"), "text")
    hold(find("box"), "box")
    // The text in the button has its own handler, and the rest of the button has another.
    hold(app.staticTexts["Own label"].firstMatch, "label")
    find("button").coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.2)).press(
      forDuration: 1)
    count += 1
    shows("\(count) button -1 0 touch true true")
    hold(find("inner"), "around")
    shows("0 pressed, 0 aimed", "presses")
    // A finger keeps the long press that an element has of its own. A secondary click has none.
    let taken = record.label
    find("own-hold").press(forDuration: 1)
    shows("0 pressed, 1 aimed", "presses")
    XCTAssertEqual(record.label, taken)
    func click(_ element: XCUIElement, _ name: String, _ keys: String = "") {
      element.rightClick()
      count += 1
      shows("\(count) \(name) 2 2 mouse true true\(keys)")
    }
    click(find("own-hold"), "around")
    click(find("text"), "text")
    click(app.staticTexts["Own label"].firstMatch, "label")
    XCUIElement.perform(withKeyModifiers: [.shift, .command]) {
      click(find("inner"), "around", " shift meta")
    }
    XCUIElement.perform(withKeyModifiers: .control) { find("text").click() }
    count += 1
    shows("\(count) text 0 1 mouse true true")
    shows("0 pressed, 1 aimed", "presses")
    // A tap still presses, also on the text with a handler.
    find("inner").tap()
    shows("1 pressed, 1 aimed", "presses")
    find("button").coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.2)).tap()
    shows("2 pressed, 1 aimed", "presses")
    app.staticTexts["Own label"].firstMatch.tap()
    shows("3 pressed, 1 aimed", "presses")
    // A field keeps its own long press.
    let before = record.label
    app.textFields["Field"].press(forDuration: 1)
    app.staticTexts["record"].tap()
    XCTAssertEqual(record.label, before)
    // Selectable text and a link with a menu keep theirs, inside a box with a handler.
    find("selectable").press(forDuration: 1)
    XCTAssertTrue(app.menuItems["Copy"].waitForExistence(timeout: 3))
    app.staticTexts["record"].tap()
    XCTAssertEqual(record.label, before)
    for (link, pressed) in [("link", 4), ("record-link", 5)] {
      find(link).press(forDuration: 1.5)
      XCTAssertTrue(app.buttons["Choose"].waitForExistence(timeout: 3), link)
      app.buttons["Choose"].firstMatch.tap()
      XCTAssertTrue(app.buttons["Choose"].waitForNonExistence(timeout: 3), link)
      shows("\(pressed) pressed, 2 aimed", "presses")
    }
    count += 1
    shows("\(count) link -1 0 touch true true")
    // A drag scrolls and runs nothing.
    let row = find("row-3")
    let y = row.frame.minY
    row.press(forDuration: 0.05, thenDragTo: find("text"))
    XCTAssertLessThan(row.frame.minY, y)
    XCTAssertEqual(record.label, "\(count) link -1 0 touch true true")
  }
}
