import XCTest

final class Observe: XCTestCase {
  func testTitleFirst() throws {
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    XCTAssert(app.staticTexts["Tide tables"].waitForExistence(timeout: 10), app.debugDescription)
    // The session publishes one flat list, which VoiceOver follows. XCTest also walks the views
    // inside the scroll view and sorts those by frame, so read only the list holding a title.
    func reading() throws -> [String] {
      func list(_ element: XCUIElementSnapshot) -> [String]? {
        let labels = element.children
          .filter { [.staticText, .button].contains($0.elementType) }.map(\.label)
        if labels.contains("Library") { return labels }
        return element.children.lazy.compactMap(list).first
      }
      return try list(app.snapshot()) ?? []
    }
    func expected(_ first: String) -> [String] {
      [
        "Library", "Thursday",
        "Tide tables", "Harbour News", first, "Seed swaps", "Garden Weekly", "Bookmark",
      ]
    }
    XCTAssertEqual(try reading(), expected("Bookmark"), app.debugDescription)
    for (title, above) in [
      ("Library", "Thursday"), ("Tide tables", "Harbour News"), ("Seed swaps", "Garden Weekly"),
    ] {
      XCTAssertLessThanOrEqual(
        app.staticTexts[above].firstMatch.frame.maxY,
        app.staticTexts[title].firstMatch.frame.minY + 0.5)
    }
    app.buttons["Bookmark"].firstMatch.tap()
    XCTAssert(app.buttons["Saved"].waitForExistence(timeout: 5))
    XCTAssertEqual(try reading(), expected("Saved"), app.debugDescription)
  }
}
