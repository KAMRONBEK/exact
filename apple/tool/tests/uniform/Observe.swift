import XCTest

final class UniformTests: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")

  /// The colour of the screen to the right of a label.
  func colour(beside label: String) throws -> String {
    let text = app.staticTexts[label]
    XCTAssertTrue(text.waitForExistence(timeout: 10), "\(label): \(app.debugDescription)")
    let screen = XCUIScreen.main.screenshot().image
    return try colour(at: CGPoint(x: text.frame.maxX + 12, y: text.frame.midY), of: screen)
  }

  func colour(at: CGPoint, of screen: UIImage) throws -> String {
    let image = try XCTUnwrap(screen.cgImage)
    var pixel = [UInt8](repeating: 0, count: 4)
    let context = try XCTUnwrap(
      CGContext(
        data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
        space: XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB)),
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    let size = CGSize(width: image.width, height: image.height)
    let from = CGPoint(x: -at.x * screen.scale, y: at.y * screen.scale - size.height)
    context.draw(image, in: CGRect(origin: from, size: size))
    return pixel[..<3].map { String(format: "%02x", $0) }.joined()
  }

  func expect(_ label: String, _ wanted: String, _ when: String) throws {
    // A picture of the screen can be a frame older than what the test did.
    var seen = ""
    for _ in 0..<20 {
      seen = try colour(beside: label)
      if seen == wanted { return }
      Thread.sleep(forTimeInterval: 0.1)
    }
    XCTFail("beside \(label) \(when) is \(seen), not \(wanted)")
  }

  /// The screen while a button is pressed.
  func screen(pressing label: String) throws -> UIImage {
    let taken = expectation(description: "a picture of the press")
    nonisolated(unsafe) var pressed: UIImage?
    DispatchQueue.global().asyncAfter(deadline: .now() + 1.5) {
      pressed = XCUIScreen.main.screenshot().image
      taken.fulfill()
    }
    app.staticTexts[label].press(forDuration: 3)
    wait(for: [taken], timeout: 10)
    return try XCTUnwrap(pressed)
  }

  /// A pressed button has its colour for that under what it holds, and its size for that.
  func holds() throws {
    try expect("Hold", "ffa500", "at rest")
    let label = app.staticTexts["Hold"].frame
    let screen = try screen(pressing: "Hold")
    XCTAssertEqual(
      try colour(at: CGPoint(x: label.maxX + 12, y: label.midY), of: screen), "008080")
    XCTAssertEqual(
      try colour(at: CGPoint(x: label.minX - 10, y: label.midY), of: screen), "ff00ff")
    try expect("Hold", "ffa500", "after the press")

    let button = app.buttons["shrink"].frame
    let edge = CGPoint(x: button.midX, y: button.minY + 5)
    XCTAssertEqual(try colour(at: edge, of: XCUIScreen.main.screenshot().image), "a52a2a")
    let small = try self.screen(pressing: "Shrink")
    XCTAssertEqual(try colour(at: edge, of: small), "ffffff")
    let inside = CGPoint(x: button.midX - 40, y: button.midY)
    XCTAssertEqual(try colour(at: inside, of: small), "a52a2a")
    Thread.sleep(forTimeInterval: 2)
    XCTAssertEqual(try colour(at: edge, of: XCUIScreen.main.screenshot().image), "a52a2a")
  }

  /// A spinner has the colour of the words beside it, and would else be grey.
  func spins() throws {
    let label = app.staticTexts["Busy"].frame
    let screen = XCUIScreen.main.screenshot().image
    var brightest = 0
    for x in stride(from: label.minX - 26, to: label.minX - 6, by: 1) {
      for y in stride(from: label.midY - 10, to: label.midY + 10, by: 1) {
        let red = try colour(at: CGPoint(x: x, y: y), of: screen).prefix(2)
        brightest = max(brightest, Int(red, radix: 16) ?? 0)
      }
    }
    XCTAssertGreaterThan(brightest, 200)
  }

  /// The page shows the picture that it copied of an element, a picture beside the element's colour.
  /// They are greys, which are the same in the space of any display: the clipboard keeps no profile.
  func copies() throws {
    app.buttons["copy"].tap()
    app.buttons["paste"].tap()
    try expect("Pasted", "000000", "in a copied picture")
    let label = app.staticTexts["Pasted"].frame
    let at = CGPoint(x: label.maxX + 90, y: label.midY)
    XCTAssertEqual(try colour(at: at, of: XCUIScreen.main.screenshot().image), "808080")
  }

  /// A hold selects in a text that a person may select, with the platform's menu, and in no other.
  func selects() {
    app.staticTexts["Yellow"].press(forDuration: 1)
    XCTAssertFalse(app.menuItems["Copy"].waitForExistence(timeout: 2), app.debugDescription)
    app.staticTexts["Some words to keep"].press(forDuration: 1)
    XCTAssertTrue(app.menuItems["Look Up"].waitForExistence(timeout: 10), app.debugDescription)
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.95)).tap()
    XCTAssertTrue(app.menuItems["Look Up"].waitForNonExistence(timeout: 10))
  }

  /// A link has CSS's colour for one, a menu when it is held, and opens the browser.
  func follows() throws {
    let link = app.links["the lake"]
    XCTAssertTrue(link.waitForExistence(timeout: 10), app.debugDescription)
    let screen = XCUIScreen.main.screenshot().image
    let down = stride(from: link.frame.minY, to: link.frame.maxY, by: 1 / screen.scale)
    let shown = try down.map { try colour(at: CGPoint(x: link.frame.midX, y: $0), of: screen) }
    XCTAssertTrue(shown.contains("0000ee"), "\(shown)")
    link.press(forDuration: 1.5)
    XCTAssertTrue(app.buttons["Copy Link"].waitForExistence(timeout: 10), app.debugDescription)
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.95)).tap()
    XCTAssertTrue(app.buttons["Copy Link"].waitForNonExistence(timeout: 10))
    link.tap()
    let browser = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
    XCTAssertTrue(browser.wait(for: .runningForeground, timeout: 20))
    app.activate()
    try expect("Purple", "800080", "after the browser")
  }

  /// The system continues a box or a picture into the safe area with a reflection of this renderer's drawing.
  func continues() throws {
    let sea = app.images["Sea"].frame
    let below = [CGPoint(x: 60, y: sea.maxY + 20), CGPoint(x: sea.midX, y: sea.maxY + 20)]
    XCTAssertGreaterThan(app.frame.maxY, below[0].y)
    let screen = XCUIScreen.main.screenshot().image
    XCTAssertEqual(try below.map { try colour(at: $0, of: screen) }, ["800080", "0000ff"])
  }

  /// The fill passes through purple and ends on the colour of a shape at rest.
  func turns() throws {
    try expect("Turning", "ff0000", "at first")
    try expect("Kept", "804080", "in a picture")
    let target = try colour(beside: "Target")
    XCTAssertNotEqual(target, "ffffff", "missing target")
    let label = app.staticTexts["Turning"].frame
    let at = CGPoint(x: label.maxX + 12, y: label.midY)
    app.buttons["turn"].tap()
    let end = Date(timeIntervalSinceNow: 10)
    var seen: [String] = []
    repeat {
      seen.append(try colour(at: at, of: XCUIScreen.main.screenshot().image))
    } while seen.last != target && Date() < end
    let between = seen.dropLast().contains { !$0.hasPrefix("00") && !$0.hasSuffix("00") }
    XCTAssertTrue(between, "\(seen)")
    XCTAssertEqual(seen.last, target, "\(seen)")
    try expect("Kept", "804080", "in a picture whose new source does not load")
  }

  /// A list with many groups has the card of each, and one line between two rows.
  func groups() throws {
    try expect("Over 0", "ffffff", "in a long list")
    var seen: Set<String> = []
    for _ in 0..<20 {
      let (over, below) = (app.staticTexts["Over 0"].frame, app.staticTexts["Below 0"].frame)
      let screen = XCUIScreen.main.screenshot().image
      let down = stride(from: over.midY, to: below.midY, by: 1 / screen.scale)
      seen = Set(try down.map { try colour(at: CGPoint(x: over.midX, y: $0), of: screen) })
      if seen == ["ffffff", "e7e7e8"] { return }
      Thread.sleep(forTimeInterval: 0.1)
    }
    XCTFail("between two rows is \(seen)")
  }

  /// A text that can be pressed is a control of UIKit, and its words are drawn once.
  func presses() throws {
    let words = app.descendants(matching: .any)["█████"].firstMatch
    XCTAssertTrue(words.waitForExistence(timeout: 10), app.debugDescription)
    let first = CGPoint(x: words.frame.minX + 8, y: words.frame.midY)
    XCTAssertEqual(try colour(at: first, of: XCUIScreen.main.screenshot().image), "ccccff")
  }

  func testDrawing() throws {
    app.launch()
    try CHECKS()
  }

  func pages() throws {
    try expect("Red", "ff0000", "at first")
    try expect("Yellow", "ffff00", "over the list")
    try expect("Inner", "00ffff", "in a list over the list")
    try expect("Purple", "800080", "over the pages")
    let list = app.staticTexts["Red"]
    let from = list.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0)).withOffset(
      CGVector(dx: 60, dy: 110))
    let to = from.withOffset(CGVector(dx: 0, dy: -90))
    from.press(forDuration: 0.05, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.3)
    try expect("Green", "00ff00", "after a scroll")
    try expect("Yellow", "ffff00", "after a scroll")
    try holds()
    try presses()
    selects()
    try follows()
    app.buttons["ask-button"].tap()
    try expect("Cyan", "00ffff", "in the dialog")
    app.buttons["done"].tap()
    XCTAssertTrue(app.buttons["open"].waitForExistence(timeout: 10))
    app.buttons["open"].tap()
    try expect("Grey", "808080", "on a pushed page")
    try expect("Dark", "008080", "in a part of the other scheme")
    try expect("Tinted", "008000", "in a picture")
    try expect("Cast", "ff8000", "in the shadow of a picture")
    try expect("Soft", "ff00ff", "in a blurred picture")
    let plain = try colour(beside: "Plain")
    XCTAssertNotEqual(plain, "ffffff", "missing plain box")
    try expect("Frosted", plain, "over a material")
    try expect("Glass", "408000", "over glass")
    try expect("Grouped", "800040", "over glass in a group")
    try expect("Painted", "804000", "in a clipped gradient")
    try expect("Purple", "800080", "over a pushed page")
    try continues()
    try turns()
    app.buttons["back"].tap()
    try expect("Green", "00ff00", "after going back")
    app.buttons["titled"].tap()
    XCTAssertTrue(app.navigationBars.staticTexts["Title"].waitForExistence(timeout: 10))
    try expect("Under", "ff0000", "under a navigation bar")
    try expect("Orange", "ffa500", "beside the pages")
    let corner = CGPoint(x: 1, y: app.staticTexts["Purple"].frame.minY + 59)
    XCTAssertEqual(
      try colour(at: corner, of: XCUIScreen.main.screenshot().image), "ffffff",
      "past the round corner of a page")
    try spins()
    // The simulator has no camera, so the host turns the button off.
    try expect("Scan", "999999", "in a button that is off")
    try groups()
    try copies()
    app.buttons["untitle"].tap()
    try expect("Green", "00ff00", "after a page with a bar")
    XCUIDevice.shared.press(.home)
    XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10))
    // The memory is given back after a second.
    Thread.sleep(forTimeInterval: 2)
    app.activate()
    try expect("Green", "00ff00", "after the background")
    try expect("Purple", "800080", "after the background")
  }

  /// UIKit has a page that a list fills higher than the scene says, and a tab list beside it lower.
  func bar() throws {
    try expect("Red", "ff0000", "in a list that fills its page")
    let tab = app.buttons["tab"].frame
    let beside = CGPoint(x: tab.minX + 12, y: tab.midY)
    XCTAssertEqual(
      try colour(at: beside, of: XCUIScreen.main.screenshot().image), "ffa500",
      "in a tab list beside the pages")
    app.buttons["open"].tap()
    try expect("Teal", "008080", "on a page over the whole screen")
  }

  /// A note that the page adds is a row, with its words.
  func notes() throws {
    app.buttons["add"].tap()
    let label = app.staticTexts["█"]
    XCTAssertTrue(label.waitForExistence(timeout: 10), app.debugDescription)
    let wanted = ["ff0000", "00ff00"]
    var seen: [String] = []
    for _ in 0..<20 where seen != wanted {
      Thread.sleep(forTimeInterval: 0.1)
      let screen = XCUIScreen.main.screenshot().image
      let (row, width) = (label.frame, app.frame.width)
      let places = [row.minX + 10, width - 30].map { CGPoint(x: $0, y: row.midY) }
      seen = try places.map { try colour(at: $0, of: screen) }
    }
    XCTAssertEqual(seen, wanted)
  }
}
