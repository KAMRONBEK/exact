import XCTest

final class UniformTests: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")

  func colour(_ x: CGFloat, _ y: CGFloat, of picture: UIImage) throws -> String {
    let image = try XCTUnwrap(picture.cgImage)
    var pixel = [UInt8](repeating: 0, count: 4)
    let context = try XCTUnwrap(
      CGContext(
        data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
        space: XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB)),
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    let size = CGSize(width: image.width, height: image.height)
    let from = CGPoint(x: -x * picture.scale, y: y * picture.scale - size.height)
    context.draw(image, in: CGRect(origin: from, size: size))
    return pixel[..<3].map { String(format: "%02x", $0) }.joined()
  }

  /// The screen some time after `act` began, while it goes on.
  func screen(after seconds: Double, _ act: () -> Void) throws -> UIImage {
    let taken = expectation(description: "a picture of the screen")
    nonisolated(unsafe) var picture: UIImage?
    DispatchQueue.global().asyncAfter(deadline: .now() + seconds) {
      picture = XCUIScreen.main.screenshot().image
      taken.fulfill()
    }
    act()
    wait(for: [taken], timeout: 20)
    return try XCTUnwrap(picture)
  }

  /// A row goes with the finger that drags it, and the rows that make place for it move.
  func drags() throws {
    let grip = app.descendants(matching: .any)["Alpha"].firstMatch
    XCTAssertTrue(grip.waitForExistence(timeout: 10), app.debugDescription)
    let row = grip.frame
    let from = grip.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    let to = from.withOffset(CGVector(dx: 0, dy: 130))
    let screen = try screen(after: 3.5) {
      from.press(forDuration: 0.6, thenDragTo: to, withVelocity: 200, thenHoldForDuration: 5)
    }
    XCTAssertEqual(try colour(200, row.midY + 130, of: screen), "0000ff", "the dragged row")
    XCTAssertEqual(try colour(200, row.midY, of: screen), "008080", "the row that moved up")
  }

  /// UIKit lifts what a menu is for over the dimmed page.
  func lifts() throws {
    let card = app.descendants(matching: .any)["card"].firstMatch.frame
    let middle = CGVector(dx: card.midX, dy: card.midY)
    let place = app.coordinate(withNormalizedOffset: .zero).withOffset(middle)
    let screen = try screen(after: 2.5) { place.press(forDuration: 3.5) }
    XCTAssertEqual(try colour(card.midX, card.midY, of: screen), "ff00ff")
    app.buttons["Delete"].tap()
  }

  /// Opening a dialog changes nothing in the scene.
  func opens() throws {
    app.buttons["sheet-button"].tap()
    let words = app.staticTexts["In the sheet"]
    XCTAssert(words.waitForExistence(timeout: 10))
    Thread.sleep(forTimeInterval: 1.5)
    let screen = XCUIScreen.main.screenshot().image
    XCTAssertEqual(try colour(300, words.frame.midY, of: screen), "00ffff")
    app.buttons["close"].tap()
  }

  /// A link is fainter while it is held. Its page does not exist, so the app stays.
  func dims() throws {
    let link = app.links["site"]
    let middle = CGPoint(x: link.frame.midX, y: link.frame.midY)
    let screen = try screen(after: 1) { link.press(forDuration: 2) }
    XCTAssertEqual(try colour(middle.x, middle.y, of: screen), "5959ff")
  }

  /// An element is there until its animation ends.
  func leaves() throws {
    let button = app.buttons["leave"]
    let place = button.frame
    let screen = try screen(after: 1.5) { button.tap() }
    XCTAssertEqual(try colour(300, place.midY, of: screen), "ff8000")
  }

  func testMoves() throws {
    app.launch()
    XCTAssertTrue(app.buttons["leave"].waitForExistence(timeout: 20), app.debugDescription)
    try leaves()
    try drags()
    try lifts()
    try dims()
    try opens()
  }
}
