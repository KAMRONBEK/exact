import XCTest

final class Observe: XCTestCase {
  func testSizingTitles() throws {
    var widths: [CGFloat] = []
    for size in ["L", "XXXL"] {
      let app = XCUIApplication(bundleIdentifier: "sizing-titles")
      app.launchArguments = [
        "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategory\(size)",
      ]
      app.launch()
      defer { app.terminate() }
      let toggle = app.buttons["plain"]
      func places(_ title: String) -> [CGFloat] {
        ["plain", "computed", "measured"].flatMap { id in
          let button = app.buttons[id]
          XCTAssertTrue(button.wait(for: \.label, toEqual: title, timeout: 5), "\(id) \(size)")
          return [button.frame.width, app.buttons["after-\(id)"].frame.minX]
        }
      }
      let reveal = places("Reveal character")
      toggle.tap()
      let hide = places("Hide")
      print("SizingTitles \(size) \(reveal) \(hide)")
      XCTAssertLessThan(hide[0], reveal[0] - 20)
      XCTAssertEqual(hide[2...], reveal[2...])
      XCTAssertEqual(reveal[2], reveal[0], accuracy: 0.5)
      app.buttons["translate"].tap()
      let masquer = places("Masquer")
      toggle.tap()
      let afficher = places("Afficher le caractère")
      XCTAssertEqual(masquer[2...3], afficher[2...3])
      XCTAssertGreaterThan(afficher[2], reveal[2])
      widths.append(reveal[4])
    }
    XCTAssertGreaterThan(widths[1], widths[0])
  }
}
