import XCTest

final class Observe: XCTestCase {
  func testCharacterRanges() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    let record = app.staticTexts["record"]
    XCTAssertTrue(record.waitForExistence(timeout: 10))
    var count = 0
    func press(_ name: String, _ x: CGFloat, _ y: CGFloat, _ range: String) {
      count += 1
      let origin = app.descendants(matching: .any)[name].firstMatch
        .coordinate(withNormalizedOffset: .zero)
      origin.withOffset(CGVector(dx: x, dy: y)).press(forDuration: 0.8)
      let found = record.wait(for: \.label, toEqual: "\(count) \(range)", timeout: 3)
      XCTAssertTrue(found, "\(name) at \(x): \(record.label), not \(count) \(range)")
    }
    func width(_ text: String, _ font: UIFont = .systemFont(ofSize: 20)) -> CGFloat {
      (text as NSString).size(withAttributes: [.font: font]).width
    }
    var before = ""
    for character in "🍵生の声を生かす👨‍👩‍👧é" {
      let left = width(before)
      let advance = width(before + String(character)) - left
      let start = before.utf16.count
      before.append(character)
      for part in [0.2, 0.8] {
        press("plain", left + advance * part, 12, "\(start) \(before.utf16.count)")
      }
    }
    // The first letter from right to left is at the right edge.
    press("hebrew", width("מים") - width("מ") * 0.2, 12, "0 1")
    press("hebrew", width("ם") * 0.2, 12, "2 3")
    press("wrapped", 3, 15, "0 1")
    press("wrapped", 3, 45, "6 7")
    // The space at which the line wraps is not on it.
    press("wrapped", width("alpha") + 2, 15, "-1 -1")
    press("clipped", width("one ") + 2, 12, "4 5")
    press("clipped", 96, 12, "-1 -1")
    // One glyph draws the f and the i.
    let serif = UIFont(name: "Baskerville", size: 20)!
    let (left, right) = (width("a ", serif), width("a fi", serif))
    for (part, range) in [(0.2, "2 3"), (0.8, "3 4")] {
      press("ligature", left + (right - left) * part, 12, range)
    }
    press("control", width("R") + 2, 12, "1 2")
    press("padded", 23, 22, "0 1")
    press("padded", 5, 22, "-1 -1")
    press("box", 50, 30, "-1 -1")
  }
}
