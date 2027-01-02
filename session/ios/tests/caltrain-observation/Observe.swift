import UIKit
import XCTest

final class Observe: XCTestCase {
  private struct ObservationFailure: LocalizedError {
    let reason: String
    init(_ reason: String) { self.reason = reason }
    var errorDescription: String? { reason }
  }

  func testCaltrainCensus() throws {
    let app = XCUIApplication(bundleIdentifier: bundleIdentifier)
    continueAfterFailure = false
    XCTAssertNotEqual(app.state, .notRunning, "the resident must already have opened Home")
    app.activate()

    let scroll = app.scrollViews.firstMatch
    let ink = app.buttons["material-ink"]
    let glass = app.buttons["material-glass"]
    for _ in 0..<3 where !ink.isHittable && scroll.exists { scroll.swipeDown() }
    // The side margin is outside the content whose text colour changes with the material.
    let sky = app.frame.insetBy(dx: 2, dy: 80)
    let edge = CGRect(x: sky.minX, y: sky.minY, width: 4, height: sky.height)
    let glassReading = observe {
      try comparison("glass", in: edge, relativeTo: app.frame, requireGradient: true) {
        try tap(ink, "Ink button")
        try waitForMaterial(app, "Ink")
      }
    }

    let deckReading = observe {
      try tap(glass, "Glass button")
      try waitForMaterial(app, "Glass")
      try tap(app.buttons["deck-toggle"], "Deck toggle")
      let cards = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "card-"))
      let card = cards.firstMatch
      guard card.waitForExistence(timeout: 5) else {
        throw ObservationFailure("the deck did not appear")
      }
      if card.frame.minY > app.frame.midY {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
        let end = start.withOffset(CGVector(dx: 0, dy: -app.frame.height * 0.45))
        start.press(
          forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
      }
      guard card.isHittable else { throw ObservationFailure("departure card is not hittable") }
      let buttons = cards.allElementsBoundByIndex
      let frames = buttons.map { $0.frame }
      guard frames.count >= 2, frames[0].intersects(frames[1]) else {
        throw ObservationFailure("the first departure does not overlap another card")
      }
      let next = buttons[1].identifier
      let deck = frames.reduce(CGRect.null) { $0.union($1) }
      let id = card.identifier
      let witness = URL(fileURLWithPath: focusWitnessPath, isDirectory: true)
      let pixels = try comparison("stack", in: deck.intersection(app.frame), relativeTo: app.frame)
      {
        try id.write(
          to: witness.appendingPathComponent("request"), atomically: true, encoding: .utf8)
        try waitForFile(
          witness.appendingPathComponent("ready"), "the turn witness was not ready for \(id)")
        try tap(app.buttons[id], "departure card \(id)")
        try waitForFile(
          witness.appendingPathComponent("committed"), "the tap did not commit focus for \(id)")
      }
      guard app.buttons[id].frame.maxY <= app.buttons[next].frame.minY else {
        throw ObservationFailure("the selected departure covers the next card")
      }
      return ["card": id, "pixels": pixels] as [String: Any]
    }
    let stationReading = observe {
      let picker = app.buttons["change-station"]
      for _ in 0..<4 where !picker.isHittable && scroll.exists { scroll.swipeDown() }
      try tap(picker, "Change station button")
      let field = app.textFields["station-search"]
      guard field.waitForExistence(timeout: 5) else {
        throw ObservationFailure("the station search field did not appear")
      }
      try tap(field, "station search field")
      field.typeKey(.downArrow, modifierFlags: [])
      let hint = app.staticTexts["search-hint"].firstMatch
      let expected = NSPredicate(format: "label == %@", "searching · last key ArrowDown")
      let observed = XCTNSPredicateExpectation(predicate: expected, object: hint)
      return XCTWaiter.wait(for: [observed], timeout: 5) == .completed
    }
    // The caller brackets these readings with the app's committed turn record.
    let census = try JSONSerialization.data(withJSONObject: [
      "station": stationReading, "glass": glassReading, "stack": deckReading,
    ])
    print("CALTRAIN-CENSUS \(String(decoding: census, as: UTF8.self))")
  }

  func testResultHover() throws {
    let app = XCUIApplication(bundleIdentifier: bundleIdentifier)
    continueAfterFailure = false
    XCTAssertTrue(XCUIDevice.shared.supportsPointerInteraction)
    app.activate()
    let result = app.buttons["station-paloalto"]
    let field = app.textFields["station-search"]
    XCTAssertTrue(result.isHittable)
    field.hover()
    result.hover()
    // On the simulator UIKit can defer the pointer crossing until a button
    // changes. A secondary click preserves the station picker.
    result.rightClick()
    field.hover()
    XCTAssertTrue(result.isHittable)
  }

  private func observe<T>(_ reading: () throws -> T) -> Any {
    do { return try reading() } catch { return ["error": error.localizedDescription] }
  }

  private func tap(_ element: XCUIElement, _ name: String) throws {
    guard element.isHittable else { throw ObservationFailure("\(name) is not hittable") }
    element.tap()
  }

  private func waitForMaterial(_ app: XCUIApplication, _ name: String) throws {
    let label = app.staticTexts.containing(NSPredicate(format: "label ENDSWITH %@", " · " + name))
      .firstMatch
    guard label.waitForExistence(timeout: 5) else {
      throw ObservationFailure("the \(name) tap did not present the expected material text")
    }
  }

  private func waitForFile(_ file: URL, _ failure: String) throws {
    let exists = NSPredicate { _, _ in FileManager.default.fileExists(atPath: file.path) }
    let observed = XCTNSPredicateExpectation(predicate: exists, object: nil)
    guard XCTWaiter.wait(for: [observed], timeout: 5) == .completed else {
      throw ObservationFailure(failure)
    }
  }

  private func comparison(
    _ name: String, in region: CGRect, relativeTo window: CGRect, requireGradient: Bool = false,
    change: () throws -> Void
  )
    throws -> Int
  {
    guard !region.isNull, !region.isEmpty, window.width > 0 else {
      throw ObservationFailure("the screenshot region is empty")
    }
    let control = try settledPixels(region, window, phase: "before interaction")
    try savePicture(name)
    try change()
    let candidate = try settledPixels(region, window, phase: "after interaction")
    try savePicture(name + "-changed")
    guard candidate.count == control.count else {
      throw ObservationFailure("the screenshot dimensions changed after interaction")
    }
    if requireGradient && control.prefix(3).elementsEqual(control.suffix(4).prefix(3)) {
      throw ObservationFailure("the glass sky has the same colour at both ends")
    }
    return stride(from: 0, to: control.count, by: 4).reduce(into: 0) { changed, pixel in
      if control[pixel..<pixel + 3] != candidate[pixel..<pixel + 3] { changed += 1 }
    }
  }

  private func savePicture(_ name: String) throws {
    guard let pictures = picturePath else { return }
    let file = URL(fileURLWithPath: pictures).appendingPathComponent("caltrain-\(name).png")
    try XCUIScreen.main.screenshot().pngRepresentation.write(to: file)
  }

  private func settledPixels(_ region: CGRect, _ window: CGRect, phase: String) throws -> [UInt8] {
    var before: [UInt8]?
    for _ in 0..<8 {
      let after = try pixels(region, window, phase: phase)
      if before == after { return after }
      before = after
      Thread.sleep(forTimeInterval: 0.15)
    }
    throw ObservationFailure("the surface kept changing \(phase)")
  }

  private func pixels(_ region: CGRect, _ window: CGRect, phase: String) throws -> [UInt8] {
    guard let screen = XCUIScreen.main.screenshot().image.cgImage else {
      throw ObservationFailure("no screenshot image \(phase)")
    }
    let scale = CGFloat(screen.width) / window.width
    let crop = region.offsetBy(dx: -window.minX, dy: -window.minY)
      .applying(CGAffineTransform(scaleX: scale, y: scale)).integral
    guard let image = screen.cropping(to: crop) else {
      throw ObservationFailure("the screenshot crop failed \(phase)")
    }
    var bytes = [UInt8](repeating: 0, count: image.width * image.height * 4)
    let drawn = bytes.withUnsafeMutableBytes { buffer in
      guard
        let context = CGContext(
          data: buffer.baseAddress, width: image.width, height: image.height, bitsPerComponent: 8,
          bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )
      else { return false }
      context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
      return true
    }
    guard drawn else { throw ObservationFailure("the screenshot could not be decoded \(phase)") }
    return bytes
  }
}
