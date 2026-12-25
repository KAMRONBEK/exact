import XCTest

final class Observe: XCTestCase {
  func testSwipeBack() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let review = app.buttons["Review"]
    let below = app.staticTexts["Outside card"]
    func open() {
      XCTAssertTrue(review.waitForExistence(timeout: 8))
      review.tap()
      XCTAssertTrue(below.waitForExistence(timeout: 8))
    }
    func drag(_ y: CGFloat, _ x: CGFloat, to end: CGFloat, _ speed: XCUIGestureVelocity = 1000) {
      let origin = app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: 0, dy: below.frame.minY + y))
      origin.withOffset(CGVector(dx: x, dy: 0)).press(
        forDuration: 0, thenDragTo: origin.withOffset(CGVector(dx: end, dy: 0)),
        withVelocity: speed, thenHoldForDuration: 0)
    }
    open()
    let right = app.frame.maxX - 10
    // At 8,000 points a second, one move passes the thresholds of both recognizers.
    let swipes: [(CGFloat, CGFloat, XCUIGestureVelocity)] = [
      (100, right, 200), (100, right, 8000), (right, 100, 1000),
    ]
    for (count, swipe) in swipes.enumerated() {
      drag(-90, swipe.0, to: swipe.1, swipe.2)
      let graded = app.staticTexts["Card \(count + 1)"]
      XCTAssertTrue(graded.waitForExistence(timeout: 5), "swipe \(count + 1) did not grade")
      XCTAssertFalse(review.exists, "swipe \(count + 1) went Back")
    }
    for (y, x) in [(120, 100), (-90, 3), (-90, 19)] as [(CGFloat, CGFloat)] {
      drag(y, x, to: right)
      open()
      XCTAssertTrue(app.staticTexts["Card 3"].exists, "Back from \(x), \(y) also graded")
    }
  }

  func testListKeepsItsDrag() throws { try drive([]) }
  func testSeededListLosesItsDrag() throws {
    try drive(["--applier-seed", "coasting-pager-keeps-touch"])
  }

  private func drive(_ arguments: [String]) throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = arguments
    app.launch()
    defer { app.terminate() }
    let up = CGVector(dx: 0, dy: -150)
    let cases = [
      ("paged", up, 360.0), ("snapped", up, 360), ("dismissing", up, 360), ("refreshing", up, 360),
      ("resized", up, 300), ("diagonal", CGVector(dx: -120, dy: -120), 720),
      ("sideways", CGVector(dx: -150, dy: -40), 720),
    ]
    func status(_ name: String) -> String {
      let named = NSPredicate(format: "label BEGINSWITH %@", "\(name):")
      return app.staticTexts.matching(named).firstMatch.label
    }
    for (name, drag, page) in cases {
      let pager = app.scrollViews[name].firstMatch
      XCTAssertTrue(pager.waitForExistence(timeout: 8), "\(name) is missing")
      try interrupt(pager.frame, with: drag)
      let settled = NSPredicate { _, _ in
        self.numbers(status(name)).suffix(3) == [page, page, 1]
      }
      let arrival = XCTNSPredicateExpectation(predicate: settled, object: nil)
      let outcome = XCTWaiter.wait(for: [arrival], timeout: 8)
      let label = status(name)
      let values = numbers(label)
      XCTAssertTrue(values[0] > 0 && values[0] < 360, "the pager was at rest: \(label)")
      XCTAssertEqual(
        values[1], name == "sideways" ? 0 : 1, "the wrong scroller took the drag: \(label)")
      XCTAssertEqual(outcome, .completed, "expected one end at \(page): \(label)")
    }
    // Every pager has been at rest since its own case, so a second end would show by now.
    for (name, _, _) in cases {
      XCTAssertEqual(numbers(status(name)).last, 1, "\(name) ended twice")
    }
  }

  private func numbers(_ label: String) -> [Double] {
    label.split { !"0123456789.-".contains($0) }.compactMap { Double($0) }
  }

  /// Flicks to the next page and starts `drag` while the pager coasts. One recorded event holds
  /// both touches because XCTest waits for the app to settle between separate gestures.
  private func interrupt(_ frame: CGRect, with drag: CGVector) throws {
    let start = CGPoint(x: frame.minX + frame.width * 0.95, y: frame.midY)
    // Cross the page midpoint before the second touch stops the pager.
    let flick = CGPoint(x: start.x - 320, y: start.y)
    let stop = CGPoint(x: start.x + drag.dx, y: start.y + drag.dy)
    try touches([[(start, 0), (flick, 0.1)], [(start, 0.15), (stop, 0.25)]])
  }

  func testPhotoContacts() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    var left = app.buttons["Left"]
    var right = app.buttons["Right"]
    XCTAssertTrue(left.waitForExistence(timeout: 10))
    let totals = app.staticTexts["totals"]
    var original = left.frame
    var spot = 0.0
    func pinch(_ from: CGFloat, _ to: CGFloat) throws {
      let (seam, y) = (original.maxX, original.midY)
      try touches(
        [-1.0, 1.0].map { sign in
          let end = CGPoint(x: seam + sign * to, y: y)
          // Both moves must reach the photo before either finger lifts.
          return [(CGPoint(x: seam + sign * from, y: y), 0), (end, 0.3), (end, 0.4)]
        })
    }
    func check(_ expected: [Double]) {
      // Wait for the commit and the spring. The next pinch starts at the scale it catches.
      let settled = NSPredicate { _, _ in
        self.numbers(totals.label) == expected + [spot]
          && abs(left.frame.width - original.width) < 0.5
      }
      let arrival = XCTNSPredicateExpectation(predicate: settled, object: nil)
      XCTAssertEqual(XCTWaiter.wait(for: [arrival], timeout: 4), .completed, totals.label)
    }
    try pinch(40, 80)
    check([1, 2, 0, 0])
    try pinch(80, 40)
    check([2, 0.5, 0, 0])
    right.press(forDuration: 0.6)
    left.tap()
    check([2, 0.5, 1, 1])
    // The photo delivers a double tap with its place in the box that handles it.
    app.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: right.frame.maxX + 20, dy: right.frame.midY)).doubleTap()
    spot = 20
    check([2, 0.5, 1, 1])
    // A sheet around the photo leaves its touches alone.
    (left, right) = (app.buttons["Sheet left"], app.buttons["Sheet right"])
    original = left.frame
    left.tap()
    right.press(forDuration: 0.6)
    check([2, 0.5, 2, 2])
    try pinch(40, 80)
    check([3, 2, 2, 2])
    // A pager around the photo turns under a press that the photo delivers.
    left = app.buttons["First page"]
    original = left.frame
    let (from, to) = (CGPoint(x: original.midX + 100, y: original.midY), original.midX - 100)
    try touches([
      (0...8).map {
        (CGPoint(x: from.x + (to - from.x) * CGFloat($0) / 8, y: from.y), Double($0) / 32)
      }
    ])
    let turned = NSPredicate { _, _ in left.frame.minX < original.minX - 300 }
    let arrival = XCTNSPredicateExpectation(predicate: turned, object: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [arrival], timeout: 4), .completed, "\(left.frame)")
    check([3, 2, 2, 2])
  }

  func testDragTakesThePress() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    var before = [Double](repeating: 0, count: 9)
    before[2] = 100
    /// Reads on a later press, so a press sent after the gesture counts too.
    func expect(_ name: String, _ changes: [Int: Double]) {
      app.buttons["Read totals"].tap()
      var after = before
      for (field, value) in changes {
        after[field] = [0, 2, 8].contains(field) ? value : after[field] + value
      }
      let totals = app.staticTexts["totals"]
      let arrived = NSPredicate { _, _ in self.numbers(totals.label) == after }
      let outcome = XCTWaiter.wait(
        for: [XCTNSPredicateExpectation(predicate: arrived, object: nil)], timeout: 2)
      let read = numbers(totals.label)
      print("UIKIT FIELD \(name): \(outcome == .completed ? "ok" : "WRONG") \(totals.label)")
      XCTAssertEqual(outcome, .completed, "\(name): \(read), expected \(after)")
      before = read.count == 9 ? read : after
    }
    /// Moves one finger through `offsets` from the middle of the button.
    func drag(
      _ label: String, _ offsets: [CGVector], at x: CGFloat = 0.5, step: Double = 0.3
    ) throws {
      let button = app.descendants(matching: .any)[label].firstMatch
      XCTAssertTrue(button.waitForExistence(timeout: 8), "\(label) is missing")
      let start = CGPoint(x: button.frame.minX + button.frame.width * x, y: button.frame.midY)
      let path = offsets.enumerated().map { index, by in
        (CGPoint(x: start.x + by.dx, y: start.y + by.dy), step * Double(index + 1))
      }
      try touches([[(start, 0)] + path])
    }
    func y(_ dy: CGFloat) -> CGVector { CGVector(dx: 0, dy: dy) }
    XCTAssertTrue(app.buttons["Sheet"].waitForExistence(timeout: 10))
    // Fields: sheet, its releases, drawer, photo, pan, swipes, presses, label, grip. The
    // sheet, drawer and grip give their place, the others how much they grow.
    app.buttons["Sheet"].tap()
    expect("tap", [6: 1])
    try drag("Sheet", [y(110)])
    expect("sheet down", [0: 120, 1: 1])
    try drag("Sheet", [y(-110)])
    expect("sheet up", [0: 0, 1: 1])
    try drag("Sheet", [y(60), y(0)])
    expect("sheet and back", [1: 1])
    try drag("Row", [y(110)])
    expect("sheet from its swipe row", [0: 120, 1: 1])
    try drag("Row", [y(-110)])
    expect("sheet back from its swipe row", [0: 0, 1: 1])
    try drag("Drawer", [y(-100)])
    expect("drawer up", [2: 200])
    try drag("Drawer", [y(100)])
    expect("drawer down", [2: 100])
    try drag("Drawer", [y(100)])
    expect("drawer at its lowest", [:])
    app.buttons["Between"].tap()
    expect("tap on a button between two gestures", [6: 1])
    try drag("Between", [y(-100)])
    expect("drawer up from a button between two gestures", [2: 200])
    try drag("Between", [y(100)])
    expect("drawer down from a button between two gestures", [2: 100])
    // Start on the text, left of the switch.
    try drag("Agree", [y(-20), y(100)], at: -1)
    expect("sheet from a label", [0: 120, 1: 1])
    try drag("Day", [y(-110)])
    expect("sheet back from a date field", [0: 0, 1: 1])
    try drag("Agree", [y(110)])
    expect("a switch keeps its drag", [7: 1])
    try drag("Grip", [y(9)], step: 0.03)
    expect("short flick", [8: 20])
    try drag("Grip", [y(-9)], step: 0.03)
    expect("short flick back", [8: 0])
    let sheet = app.buttons["Sheet"].frame
    let held = CGPoint(x: sheet.midX - 30, y: sheet.midY)
    let joined = CGPoint(x: sheet.midX + 30, y: sheet.midY)
    try touches([
      [(held, 0), (CGPoint(x: held.x, y: held.y + 20), 0.2), (held, 0.6)],
      [(joined, 0.3), (joined, 0.5)],
    ])
    expect("second finger", [1: 1])
    try drag("Pan", [CGVector(dx: 60, dy: 0)])
    expect("pan", [4: 1])
    try drag("Photo", [CGVector(dx: 60, dy: 0)])
    expect("photo", [3: 1])
    try drag("Photo", [CGVector(dx: 60, dy: 0), .zero])
    expect("photo and back", [3: 1])
    let photo = app.buttons["Photo"].frame
    let finger = CGPoint(x: photo.midX - 20, y: photo.midY)
    let other = CGPoint(x: photo.midX + 20, y: photo.midY)
    try touches([
      [(finger, 0), (finger, 0.6)], [(other, 0.1), (CGPoint(x: other.x + 60, y: other.y), 0.5)],
    ])
    expect("pinch around a still finger", [3: 1])
    try drag("Swipe", [CGVector(dx: -110, dy: 0)])
    expect("swipe", [5: 1])
    try drag("Swipe", [CGVector(dx: -20, dy: 0)])
    expect("short swipe", [6: 1])
    app.buttons["Card"].tap()
    expect("tap on a button around a pan", [6: 1])
    try drag("Card", [CGVector(dx: 60, dy: 0)])
    expect("pan inside a button", [4: 1])
    try drag("Card", [CGVector(dx: 7, dy: 0)])
    expect("pan of 7 points inside a button", [4: 1, 6: 1])
    try drag("Slip", [CGVector(dx: -110, dy: 0)])
    expect("swipe inside a button", [5: 1])
    try drag("Slip", [CGVector(dx: -50, dy: 0)], at: 0.9)
    expect("short swipe inside a button", [6: 1])
    try drag("Hold", [.zero], step: 0.8)
    expect("hold inside a button", [5: 1])
    /// Rests two fingers, each `apart` from the middle of its button. They land and lift at
    /// once, because XCTest can swap the paths of two fingers with different times.
    func rest(_ labels: [String], apart: CGFloat = 0) throws {
      let points = zip(labels, [-apart, apart]).map { label, dx in
        let frame = app.buttons[label].frame
        return CGPoint(x: frame.midX + dx, y: frame.midY)
      }
      try touches(points.map { [($0, 0), ($0, 0.2)] })
    }
    try rest(["Hold", "Hold"], apart: 12)
    expect("two fingers on a gesture inside a button", [6: 1])
    try rest(["Card", "Card"], apart: 15)
    expect("two fingers on a pan inside a button", [6: 1])
    try rest(["Card", "Slip"])
    expect("two buttons at once", [6: 2])
    app.buttons["Line"].tap()
    expect("tap on a button in a list", [6: 1])
    try drag("Line", [y(-16)])
    expect("list scrolled by a button", [:])
    try drag("Sheet", [y(7)])
    expect("tap that moves 7 points", [1: 1, 6: 1])
    app.buttons["Sheet"].tap()
    expect("last tap", [6: 1])
  }

  func testTextAreaDismissal() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let editor = app.textViews.firstMatch
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(editor.waitForExistence(timeout: 10))
    for (lines, marker) in [(0, "7"), (48, "8")] {
      editor.tap()
      XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
      app.typeText(String(repeating: "1\n", count: lines) + marker)
      let value = try XCTUnwrap(editor.value as? String)
      XCTAssertEqual(value.filter { $0 == "\n" }.count, lines)
      XCTAssertTrue(value.contains(marker))

      let frame = keyboard.frame
      let start = CGPoint(x: editor.frame.midX, y: frame.minY - 130)
      let partial = CGPoint(x: start.x, y: frame.minY + frame.height * 0.42)
      try touches([[(start, 0), (partial, 0.45), (start, 0.9)]])
      XCTAssertTrue(keyboard.exists)
      app.typeText("2")
      XCTAssertEqual(
        editor.value as? String, value.replacingOccurrences(of: marker, with: marker + "2"))

      let end = CGPoint(x: start.x, y: frame.maxY - 14)
      try touches([[(start, 0), (end, 0.45)]])
      XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
      print("UIKIT FIELD dismissal lines=\(lines + 1)")
    }
  }

  func testListSelection() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    func expect(_ value: String) {
      let status = app.staticTexts[value]
      XCTAssertTrue(status.exists || status.waitForExistence(timeout: 4), value)
    }
    let a = app.buttons["A"]
    let b = app.buttons["B"]
    let c = app.buttons["C"]
    expect("Selected [off]")
    a.tap()
    expect("Opened [A]")
    let original = a.frame
    app.buttons["Select"].tap()
    expect("Selected []")
    XCTAssertGreaterThan(a.frame.minX, original.minX)
    XCTAssertGreaterThan(b.frame.height, a.frame.height)
    c.tap()
    expect("Selected [C]")
    c.tap()
    expect("Selected []")
    c.tap()
    a.tap()
    expect("Selected [A,C]")
    expect("Opened [A]")
    XCTAssertTrue(a.isSelected && c.isSelected && !b.isSelected)
    app.buttons["Away"].tap()
    XCTAssertFalse(a.exists || c.exists)
    app.buttons["Update"].tap()
    expect("Selected [A]")
    app.buttons["Batch"].tap()
    expect("Batch [A]")
    app.buttons["Top"].tap()
    XCTAssertTrue(a.waitForExistence(timeout: 4))
    XCTAssertTrue(a.isSelected && !app.buttons["new"].isSelected)
    let circle = a.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
      .withOffset(CGVector(dx: (original.minX - a.frame.minX) / 2, dy: 0))
    circle.tap()
    expect("Selected []")
    app.buttons["Done"].tap()
    expect("Selected [off]")
    XCTAssertEqual(a.frame.minX, original.minX, accuracy: 1)
    b.tap()
    expect("Opened [B]")

    let first = app.buttons["new"].frame
    let last = b.frame
    func sweep(_ from: CGFloat, _ to: CGFloat) throws {
      try touches(
        [-24.0, 24.0].map { offset in
          let x = first.midX + offset
          return [(CGPoint(x: x, y: from), 0), (CGPoint(x: x, y: to), 0.4)]
        })
    }
    try sweep(first.midY, last.midY)
    expect("Selected [new,A,B]")
    XCTAssertTrue(a.isSelected && b.isSelected)
    try sweep(last.midY, first.midY)
    expect("Selected []")
    expect("Opened [B]")
    app.buttons["Edit"].tap()
    app.buttons["Fill"].tap()
    let second = app.buttons["Second"]
    let inEdit = second.frame
    second.tap()
    expect("Opened [B]")
    XCTAssertTrue(second.isSelected)
    app.buttons["End"].tap()
    let initial = second.frame
    XCTAssertEqual(inEdit.width, initial.width - 44, accuracy: 1)
    XCTAssertEqual(inEdit.minX, initial.minX, accuracy: 1)
    app.buttons["Edit"].tap()
    XCTAssertEqual(second.frame, inEdit)
    second.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5))
      .withOffset(CGVector(dx: 22, dy: 0)).tap()
    XCTAssertTrue(second.isSelected)
    app.buttons["End"].tap()
    second.tap()
    expect("Link detail")
  }

  private func touches(_ paths: [[(CGPoint, Double)]]) throws {
    typealias Point = @convention(c) (AnyObject, Selector, CGPoint, Double) -> Unmanaged<AnyObject>
    typealias Move = @convention(c) (AnyObject, Selector, CGPoint, Double) -> Void
    typealias Lift = @convention(c) (AnyObject, Selector, Double) -> Void
    typealias Record = @convention(c) (AnyObject, Selector, NSString, Int) -> Unmanaged<AnyObject>
    typealias Send = @convention(c) (AnyObject, Selector, UnsafeMutableRawPointer?) -> Bool
    func method<T>(_ object: AnyObject, _ name: String, _: T.Type) throws -> (Selector, T) {
      let selector = NSSelectorFromString(name)
      return (selector, unsafeBitCast(try XCTUnwrap(object.method(for: selector)), to: T.self))
    }
    func allocate(_ name: String) throws -> AnyObject {
      let type = try XCTUnwrap(NSClassFromString(name)) as AnyObject
      return try XCTUnwrap(type.perform(NSSelectorFromString("alloc"))).takeUnretainedValue()
    }
    let blank = try allocate("XCSynthesizedEventRecord")
    let (named, record) = try method(blank, "initWithName:interfaceOrientation:", Record.self)
    let event = record(blank, named, "drag", 1).takeRetainedValue()
    for points in paths {
      let (start, time) = try XCTUnwrap(points.first)
      let raw = try allocate("XCPointerEventPath")
      let (touch, begin) = try method(raw, "initForTouchAtPoint:offset:", Point.self)
      let path = begin(raw, touch, start, time).takeRetainedValue()
      let (step, move) = try method(path, "moveToPoint:atOffset:", Move.self)
      for (point, offset) in points.dropFirst() { move(path, step, point, offset) }
      let (end, lift) = try method(path, "liftUpAtOffset:", Lift.self)
      lift(path, end, try XCTUnwrap(points.last).1)
      _ = event.perform(NSSelectorFromString("addPointerEventPath:"), with: path)
    }
    let (send, synthesize) = try method(event, "synthesizeWithError:", Send.self)
    XCTAssertTrue(synthesize(event, send, nil), "XCTest refused the touches")
  }
}
