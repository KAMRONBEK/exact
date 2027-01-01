import XCTest

final class Observe: XCTestCase {
  func testStripReorder() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let snap = app.scrollViews["snap"]
    XCTAssertTrue(snap.waitForExistence(timeout: 10), app.debugDescription)
    let from = CGPoint(x: snap.frame.minX + 30, y: snap.frame.minY + 54)
    let to = CGPoint(x: from.x + 84, y: from.y)
    try touches([[(from, 0), (to, 0.35), (to, 0.55)]])
    let landed = app.staticTexts["snap-landed"]
    XCTAssertTrue(landed.wait(for: \.label, toEqual: "B:0", timeout: 5), landed.label)
    for rtl in [false, true] {
      let name = rtl ? "backward" : "forward"
      let strip = app.scrollViews[name]
      XCTAssertTrue(strip.waitForExistence(timeout: 10), app.debugDescription)
      if rtl {
        let position = app.staticTexts["backward-landed"]
        func press(_ button: String, _ expected: String) {
          app.buttons[button].tap()
          XCTAssertTrue(position.wait(for: \.label, toEqual: expected, timeout: 5), position.label)
        }
        press("align", "B:0")
        press("save", "A:0")
        press("restore", "B:0")
        press("part", "B:23")
        press("save", "A:0")
        press("restore", "B:23")
        press("save", "A:0")
      }
      let port = strip.frame
      func point(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
        CGPoint(x: rtl ? port.maxX - x : port.minX + x, y: port.minY + y)
      }
      let last = app.descendants(matching: .any)[name + "-grip-D"]
      let result = app.staticTexts[name + "-drop"]
      XCTAssertFalse(last.isHittable)
      try touches([[(point(200, 54), 0), (point(12, 54), 0.3), (point(12, 54), 0.5)]])
      XCTAssertTrue(last.wait(for: \.isHittable, toEqual: true, timeout: 5), app.debugDescription)
      try touches([[(point(12, 54), 0), (point(210, 54), 0.3), (point(210, 54), 0.5)]])
      let first = app.descendants(matching: .any)[name + "-grip-A"]
      XCTAssertTrue(first.wait(for: \.isHittable, toEqual: true, timeout: 5))
      XCTAssertEqual(first.label, "Move A")
      XCTAssertEqual(result.label, "Ready")
      try touches([
        [
          (point(18, 15), 0), (point(210, 15), 0.3), (point(210, 15), 1.4),
          (point(108, 15), 1.65), (point(108, 15), 1.8),
        ]
      ])
      XCTAssertTrue(
        result.wait(for: \.label, toEqual: "1 moved A before D", timeout: 5), app.debugDescription)
      XCTAssertEqual(app.staticTexts[name + "-order"].label, "B C A D")
      XCTAssertTrue(last.isHittable)
    }
  }

  func testPinchGrid() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let grid = app.descendants(matching: .any)["grid"]
    XCTAssertTrue(grid.waitForExistence(timeout: 10), app.debugDescription)
    XCTAssertTrue(app.staticTexts["3 columns, 0 releases"].exists)
    let frame = grid.frame
    try touches(
      [-1.0, 1.0].map { side in
        (0...10).map { i in
          (CGPoint(x: frame.midX + side * (60 + CGFloat(i) * 3), y: frame.midY), Double(i) * 0.04)
        }
      })
    XCTAssertTrue(
      app.staticTexts["2 columns, 1 releases"].waitForExistence(timeout: 5), app.debugDescription)
    XCTAssertFalse(app.buttons["Last"].isHittable)
    grid.swipeUp()
    XCTAssertTrue(app.buttons["Last"].wait(for: \.isHittable, toEqual: true, timeout: 5))
  }

  func testTouchFacts() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    func contact(_ name: String, _ target: String) throws -> [Substring] {
      let fields = app.staticTexts[name].label.split(separator: " ")
      XCTAssertEqual(fields.first, Substring(target))
      let size = fields.dropFirst().prefix(2).compactMap { Double($0) }
      let width = try XCTUnwrap(size.first)
      XCTAssertGreaterThan(width, 0)
      XCTAssertEqual(size, [width, width])
      return fields
    }
    let drag = app.staticTexts["Drag"]
    XCTAssertTrue(drag.waitForExistence(timeout: 10))
    let start = CGPoint(x: drag.frame.minX + 10, y: drag.frame.midY)
    let end = CGPoint(x: start.x + 120, y: start.y + 80)
    try touches([[(start, 0), (end, 0.3), (end, 0.4)]])
    _ = try contact("start", "handle")
    let result = app.staticTexts["end"].label.split(separator: " ")
    guard result.count == 4 else { return XCTFail(app.debugDescription) }
    XCTAssertEqual(result.prefix(2), ["card", "true"])
    XCTAssertEqual(try XCTUnwrap(Double(result[2])), 120, accuracy: 2)
    XCTAssertEqual(try XCTUnwrap(Double(result[3])), 80, accuracy: 2)
    app.staticTexts["Hold"].press(forDuration: 1)
    XCTAssertEqual(try contact("menu", "label").dropFirst(3), ["0", "0", "false", "false", "-1"])
    app.staticTexts["Second"].tap()
    XCTAssertEqual(app.staticTexts["hit"].label, "second at 100")
  }

  func testPointerPad() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let pad = app.descendants(matching: .any)["pad"]
    XCTAssertTrue(pad.waitForExistence(timeout: 10))
    let inner = pad.frame.insetBy(dx: 6, dy: 6)
    var previous = 0
    for n in 1...2 {
      let start = CGPoint(x: inner.minX + CGFloat(n * 70), y: inner.minY + 60)
      let corner = CGPoint(x: start.x, y: start.y + 120)
      let end = CGPoint(x: start.x + 80, y: corner.y)
      try touches([[(start, 0), (corner, 0.08), (end, 0.16)]])
      XCTAssertTrue(app.staticTexts["\(n) saved, 0 pending"].waitForExistence(timeout: 5))
      let contact = try XCTUnwrap(Int(app.staticTexts["last-contact"].label))
      XCTAssertGreaterThan(contact, previous)
      previous = contact
      let points = app.staticTexts["points"].label.split(separator: "/").map {
        $0.split(separator: ",").compactMap { Double($0) }
      }
      XCTAssertGreaterThan(points.count, 2)
      guard let first = points.first, let last = points.last, points.allSatisfy({ $0.count == 3 })
      else { return XCTFail("Missing point or timestamp") }
      XCTAssertEqual(first[0], Double(n * 70), accuracy: 2)
      XCTAssertEqual(first[1], 60, accuracy: 2)
      XCTAssertTrue(points.contains { abs($0[0] - first[0]) < 10 && abs($0[1] - 180) < 10 })
      XCTAssertEqual(last[0], Double(n * 70 + 80), accuracy: 2)
      XCTAssertEqual(last[1], 180, accuracy: 2)
      XCTAssertLessThan(first[2], last[2])
      for (a, b) in zip(points, points.dropFirst()) {
        XCTAssertLessThanOrEqual(a[2], b[2])
        XCTAssertTrue(a[0] != b[0] || a[1] != b[1], "Repeated position at \(a)")
      }
    }
  }

  @MainActor func testEventFacts() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    func expect(_ text: String) {
      XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 5), app.debugDescription)
    }
    expect("Ready")
    app.buttons["Save"].tap()
    expect("icon[touch] false false false")
    app.textFields["Search"].tap()
    app.typeKey("a", modifierFlags: [])
    expect("a query true false false")
    app.typeKey("b", modifierFlags: [])
    expect("b query false false false")
    app.typeKey("s", modifierFlags: [.command, .shift])
    expect("save[] false false false")
  }

  func testPointer() throws {
    let subject = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    subject.launch()
    defer { subject.terminate() }
    func expect(_ label: String) {
      XCTAssertTrue(
        subject.staticTexts[label].waitForExistence(timeout: 4), subject.debugDescription)
    }
    let talk = subject.buttons["Talk"]
    XCTAssertTrue(talk.waitForExistence(timeout: 5))
    talk.press(forDuration: 0.4)
    expect("Events DUP")
    let draw = subject.buttons["Draw"]
    let origin = draw.frame
    let middle = CGVector(dx: 0.5, dy: 0.5)
    let start = draw.coordinate(withNormalizedOffset: middle)
    start.press(forDuration: 0.2, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -65)))
    expect("Moved")
    expect("Events DUPDU")
    XCTAssertEqual(draw.frame, origin)
    subject.buttons["Interrupt"].press(forDuration: 1)
    expect("Sheet DUPDUS")
    subject.buttons["Dismiss"].tap()
    expect("Events DUPDUS")
    let box = subject.staticTexts["Fallback"]
    XCTAssertTrue(box.waitForExistence(timeout: 5))
    let drag = box.coordinate(withNormalizedOffset: middle)
    drag.press(forDuration: 0.1, thenDragTo: drag.withOffset(CGVector(dx: 0, dy: -120)))
    expect("Events DUPDUSDU")
    XCTAssertLessThan(draw.frame.minY, origin.minY)
    subject.launch()
    XCTAssertTrue(talk.waitForExistence(timeout: 5))
    subject.staticTexts["First"].tap()
    expect("Second")
    subject.staticTexts["Second"].tap()
    expect("Third")
    subject.buttons["Route"].press(forDuration: 1)
    expect("Route S")
    subject.launch()
    XCTAssertTrue(talk.waitForExistence(timeout: 5))
    let row = subject.buttons["Alpha"]
    row.tap()
    expect("Events DUP")
    let point = row.coordinate(withNormalizedOffset: middle)
    point.press(forDuration: 0.2, thenDragTo: point.withOffset(CGVector(dx: 70, dy: 0)))
    expect("Moved")
    point.press(forDuration: 0.1, thenDragTo: point.withOffset(CGVector(dx: 0, dy: -130)))
    expect("Events DUPDUDC")
    subject.launch()
    XCTAssertTrue(talk.waitForExistence(timeout: 5))
    let center = CGPoint(x: talk.frame.midX, y: talk.frame.midY)
    let second = CGPoint(x: center.x + 50, y: center.y)
    try touches([
      [(center, 0), (center, 0.3)],
      [(second, 0.1), (CGPoint(x: second.x + 10, y: second.y), 0.4), (second, 0.5)],
    ])
    expect("Events DU")
    let down = talk.coordinate(withNormalizedOffset: middle)
    down.press(forDuration: 0.1, thenDragTo: down.withOffset(CGVector(dx: 0, dy: -135)))
    expect("Events DUDC")
    XCTAssertLessThan(draw.frame.minY, origin.minY)
  }

  func testChoiceActivates() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    func hears(_ name: String) {
      XCTAssertTrue(
        app.staticTexts[name].waitForExistence(timeout: 5),
        "expected \(name) in \(app.staticTexts.allElementsBoundByIndex.map(\.label))")
    }
    hears("none")
    app.switches["Switch"].tap()
    hears("switch")
    app.buttons["Size"].tap()
    app.buttons["Large"].tap()
    hears("select")
    app.sliders["Level"].adjust(toNormalizedSliderPosition: 0.8)
    hears("level")
    // Only the input event of a drag runs this action.
    app.sliders["Drag"].adjust(toNormalizedSliderPosition: 0.8)
    hears("refused")
  }

  func testReviewCues() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = ["--review-suite"]
    app.launch()
    XCTAssertTrue(app.staticTexts["Done"].waitForExistence(timeout: 5))
    app.terminate()
    app.launchArguments = []
    app.launch()
    defer { app.terminate() }
    let card = app.descendants(matching: .any).matching(identifier: "review-card").firstMatch
    XCTAssertTrue(card.waitForExistence(timeout: 5))
    func grade(_ distance: CGFloat, _ result: String) {
      let center = card.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      center.press(forDuration: 0.05, thenDragTo: center.withOffset(CGVector(dx: distance, dy: 0)))
      XCTAssertTrue(app.staticTexts[result].waitForExistence(timeout: 5))
    }
    grade(130, "Done")
    app.buttons["Haptics: on"].tap()
    XCTAssertTrue(app.buttons["Haptics: off"].waitForExistence(timeout: 5))
    grade(-130, "Retry")
  }

  func testSwipeBack() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let review = app.buttons["Review"]
    let below = app.staticTexts["Outside card"]
    // The build links the bar because a page has a header. No page has a bar property.
    let title = app.navigationBars["Study"].staticTexts["Study"]
    func open() {
      XCTAssertTrue(review.waitForExistence(timeout: 8))
      XCTAssertTrue(title.waitForExistence(timeout: 5), "the first page has no title")
      review.tap()
      XCTAssertTrue(below.waitForExistence(timeout: 8))
      XCTAssertTrue(title.waitForExistence(timeout: 5), "the pushed page has no title")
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
    // Two ninths of the width stay short of a knee at a quarter of it.
    drag(-90, 100, to: 100 + app.frame.width * 2 / 9, 200)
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

  func testCardDelete() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let story = app.staticTexts["A short story"]
    let essay = app.staticTexts["An essay"]
    XCTAssertTrue(story.waitForExistence(timeout: 8))
    let start = story.frame
    func drag(_ card: XCUIElement, _ x: CGFloat, _ y: CGFloat = 0) {
      let from = app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: app.frame.width - 60, dy: card.frame.midY))
      from.press(
        forDuration: 0, thenDragTo: from.withOffset(CGVector(dx: x, dy: y)), withVelocity: 400,
        thenHoldForDuration: 0.1)
    }
    func settle(_ message: String, _ done: @escaping () -> Bool) {
      let ready = NSPredicate { _, _ in done() }
      let wait = XCTNSPredicateExpectation(predicate: ready, object: nil)
      XCTAssertEqual(XCTWaiter.wait(for: [wait], timeout: 5), .completed, message)
    }
    let storyDelete = app.buttons["A short story-delete"]
    let essayDelete = app.buttons["An essay-delete"]
    // A closed card's Delete waits past the card, where the swipe clips it.
    let edge = storyDelete.frame.minX
    func shows(_ delete: XCUIElement) -> Bool { abs(delete.frame.maxX - edge) < 1 }
    func waits(_ delete: XCUIElement) -> Bool { abs(delete.frame.minX - edge) < 1 }
    drag(story, -110)
    settle("a short swipe reveals Delete") { shows(storyDelete) && waits(essayDelete) }
    drag(essay, -110)
    settle("the second card closes the first") { shows(essayDelete) && waits(storyDelete) }
    app.staticTexts["Reading queue"].tap()
    settle("a tap elsewhere closes the card") { waits(essayDelete) }
    drag(story, 0, -120)
    settle("a vertical drag on a card scrolls the queue") {
      story.frame.minY < start.minY - 60 && waits(storyDelete)
    }
    XCTAssertTrue(app.staticTexts["6 left"].exists)
    drag(essay, -280)
    settle("a full swipe deletes") { app.staticTexts["5 left"].exists && !essay.exists }
    let poem = app.staticTexts["A poem"]
    let poemDelete = app.buttons["A poem-delete"]
    drag(poem, -110)
    settle("Delete is offered again") { shows(poemDelete) }
    poemDelete.tap()
    settle("a tap on Delete deletes") { app.staticTexts["4 left"].exists && !poem.exists }
  }

  func testSwipeState() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let log = app.staticTexts["log"]
    XCTAssertTrue(log.waitForExistence(timeout: 8))
    var expected: [String: [String]] = [:]
    func heard() -> [String: [String]] {
      let words = log.label.split(separator: " ").dropFirst()
      return words.reduce(into: [:]) { all, word in
        let parts = word.split(separator: ":").map(String.init)
        all[parts[0], default: []].append(parts.count > 1 ? parts[1] : "")
      }
    }
    // Two rows can change in one gesture. Each has an order of its own.
    func settle(_ message: String, _ steps: [(String, String)], line: UInt = #line) {
      for (row, state) in steps { expected[row, default: []].append(state) }
      let ready = NSPredicate { _, _ in heard() == expected }
      let wait = XCTNSPredicateExpectation(predicate: ready, object: nil)
      XCTAssertEqual(
        XCTWaiter.wait(for: [wait], timeout: 6), .completed, "\(message): \(log.label)", line: line)
    }
    func rowFrame(_ row: String) -> CGRect {
      let labels = [
        "ltr": "Word ltr", "rtl": "Word rtl", "Moved": "Closed by its offset",
        "Resized": "Closed by its actions",
      ]
      if let label = labels[row] { return app.staticTexts[label].frame }
      return app.descendants(matching: .any)[row].firstMatch.frame
    }
    func drag(_ row: String, _ x: CGFloat, _ y: CGFloat = 0) {
      let frame = rowFrame(row)
      let middle = min(max(frame.midX, 130), app.frame.width - 130)
      let from = app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: middle - x / 2, dy: frame.midY))
      from.press(
        forDuration: 0, thenDragTo: from.withOffset(CGVector(dx: x, dy: y)), withVelocity: 400,
        thenHoldForDuration: 0.1)
    }

    drag("Eggs", -20)
    drag("Eggs", -110)
    settle("only a swipe that opens the row is heard", [("Eggs", "open")])
    drag("Oats", -110)
    settle("another row closes the first", [("Eggs", "closed"), ("Oats", "open")])
    app.staticTexts["Away"].tap()
    settle("a tap elsewhere closes the row", [("Oats", "closed")])
    drag("Oats", -110)
    settle("the row opens again", [("Oats", "open")])
    drag("Oats", 110)
    settle("a drag back closes the row", [("Oats", "closed")])
    drag("Eggs", -110)
    settle("the first row opens again", [("Eggs", "open")])
    func tapAction(_ row: String, x: CGFloat) {
      let frame = rowFrame(row)
      app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: frame.midY)).tap()
    }
    tapAction("Eggs", x: app.frame.width - 40)
    settle("a deleted row says that it closed", [("Eggs", "closed")])
    drag("Plums", -300)
    let gone = NSPredicate(format: "exists == false")
    let plums = app.staticTexts["Plums"]
    let left = XCTNSPredicateExpectation(predicate: gone, object: plums)
    XCTAssertEqual(XCTWaiter.wait(for: [left], timeout: 6), .completed)

    for row in ["ltr", "rtl"] {
      for x: CGFloat in [150, -150] {
        drag(row, x)
        settle("\(row) opens at each edge", [(row, "open")])
        app.staticTexts["Away"].tap()
        settle("\(row) closes", [(row, "closed")])
      }
    }
    drag("ltr", 150)
    settle("the leading action shows", [("ltr", "open")])
    tapAction("ltr", x: 30)
    settle("a choice closes the row", [("ltr!", ""), ("ltr", "closed")])

    drag("Dal", 110)
    settle("a right-to-left row shows Delete at its left", [("Dal", "open")])
    app.staticTexts["Away"].tap()
    settle("its start is at the right", [("Dal", "closed")])
    drag("Oats", -110)
    settle("the card opens", [("Oats", "open")])
    drag("rtl", 0, -70)
    settle("the page closes the card", [("Oats", "closed")])
    drag("rtl", 0, 70)
    drag("ltr", -150)
    settle("open before page scroll", [("ltr", "open")])
    drag("rtl", 0, -70)
    settle("the page closes the row", [("ltr", "closed")])
    drag("rtl", 0, 70)
    drag("Moved", -110)
    settle(
      "the app closes a row by its offset",
      [
        ("Moved", "open"), ("Moved", "closed"), ("direct", "40"), ("smooth", "40"),
      ])
    drag("Resized", -110)
    settle(
      "only the swipe ends a scroll",
      [
        ("Resized", "open"), ("end!", ""), ("Resized", "closed"), ("direct", "0"), ("smooth", "0"),
      ])
    app.buttons["expose"].tap()
    settle("the app opens a row", [("Moved", "open")])
    drag("rtl", 0, -70)
    settle("the page closes the written row", [("Moved", "closed")])
    drag("rtl", 0, 70)
    drag("Rye", -110)
    settle("a row of a plain list opens", [("Rye", "open")])
    app.buttons["Rye-delete"].tap()
    settle("its finished action closes it", [("Rye!", ""), ("Rye", "closed")])

    drag("Map", -110)
    settle("a grouped row opens", [("Map", "open")])
    drag("Trail", -110)
    settle("the next drag closes it", [("Map", "closed")])
    RunLoop.current.run(until: Date().addingTimeInterval(1))
    XCTAssertEqual(heard(), expected, "a row said something twice")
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

  func testFlicksTurn() throws { try flicks([]) }
  func testSeededFlicksReturn() throws { try flicks(["--applier-seed", "snap-ignores-flick"]) }

  /// Drags rails whose stops are not as wide as the view, and one that UIKit itself pages. A drag is
  /// a list of places along the rail, in points from its start, and the seconds at which the finger
  /// is there. One recorded event holds all drags of a case, so a busy machine cannot spread them.
  /// XCTest leaves out the time between them: each touch comes in the frame of the last release.
  private func flicks(_ arguments: [String]) throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = arguments
    app.launch()
    defer { app.terminate() }
    typealias Drag = [(Double, Double)]
    func flick(_ way: Double, _ number: Int = 0) -> Drag {
      [(0, 0.2 * Double(number)), (70 * way, 0.2 * Double(number) + 0.1)]
    }
    let five = (0..<5).map { flick(1, $0) }
    let turned: Drag = [(0, 0), (120, 0.2), (60, 0.3)]
    let cases: [(rail: String, what: String, drags: [Drag], travel: ClosedRange<Double>)] = [
      ("paged", "five flicks", five, 1800...1800),
      ("paged", "turned back", [turned], 0...0),
      ("narrow", "five flicks", five, 1500...1500),
      ("narrow", "turned back", [turned], 0...0),
      ("narrow", "turned past its start", [[(0, 0), (60, 0.2), (-20, 0.3)]], -300 ... -300),
      ("narrow", "a flick back", [flick(-1)], -300 ... -300),
      ("narrow", "a flick back during a turn", [flick(1), flick(-1, 1)], 0...0),
      ("narrow", "a slow drag", [[(0, 0), (70, 0.4)]], 0...0),
      ("padded", "five flicks", five, 1500...1500),
      ("mirrored", "five flicks", five, 1500...1500),
      ("mirrored", "a flick back", [flick(-1)], -300 ... -300),
      ("upright", "five flicks", five, 1400...1400),
      ("upright", "a flick back", [flick(-1)], -280 ... -280),
      ("free", "a short flick", [[(0, 0), (30, 0.1)]], 120...120),
      ("free", "a strong flick", [[(0, 0), (200, 0.06)]], 480...1920),
    ]
    func status(_ rail: String) -> [Double] {
      let named = NSPredicate(format: "label BEGINSWITH %@", "\(rail):")
      return numbers(app.staticTexts.matching(named).firstMatch.label)
    }
    XCTAssertTrue(app.scrollViews["paged"].waitForExistence(timeout: 10))
    for (rail, what, drags, travel) in cases {
      let port = app.scrollViews[rail].frame
      let before = status(rail)
      try touches(
        drags.map { drag in
          drag.map { place, time in
            // The finger moves on a slight arc, like a thumb.
            let (along, across) = (0.7 * port.width - place, 0.3 * place)
            return rail == "upright"
              ? (CGPoint(x: port.midX + across, y: port.maxY - 60 - place), time)
              : (CGPoint(x: port.minX + along, y: port.midY - 0.1 * across), time)
          }
        })
      let settled = NSPredicate { _, _ in
        let now = status(rail)
        return now[1] > before[1] && travel.contains(now[0] - before[0])
      }
      let arrival = XCTNSPredicateExpectation(predicate: settled, object: nil)
      let outcome = XCTWaiter.wait(for: [arrival], timeout: 6)
      XCTAssertEqual(
        outcome, .completed, "\(rail) after \(what): \(before[0]) to \(status(rail)[0])")
    }
  }

  func testRightToLeftReachesItsEnd() { rightToLeft([]) }

  /// Content that reads from right to left starts at the right edge and continues to the left.
  private func rightToLeft(_ arguments: [String]) {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = arguments
    app.launch()
    defer { app.terminate() }
    XCTAssertTrue(app.scrollViews["plain"].waitForExistence(timeout: 10))
    /// The distance of a card from the edge of its scroller where reading starts, or ends.
    func gap(_ rail: String, _ card: Int, atEnd: Bool = false) -> CGFloat {
      let (port, card) = (app.scrollViews[rail].frame, app.staticTexts["\(rail) \(card)"].frame)
      return atEnd ? card.minX - port.minX : port.maxX - card.maxX
    }
    func offset(_ rail: String) -> Double {
      let named = NSPredicate(format: "label BEGINSWITH %@", "\(rail):")
      return numbers(app.staticTexts.matching(named).firstMatch.label).last ?? .nan
    }
    func rests(_ what: String, _ rail: String, _ card: Int, atEnd: Bool = false) {
      let there = NSPredicate { _, _ in abs(gap(rail, card, atEnd: atEnd)) < 1 }
      let arrival = XCTNSPredicateExpectation(predicate: there, object: nil)
      XCTAssertEqual(
        XCTWaiter.wait(for: [arrival], timeout: 4), .completed,
        "\(rail) \(what): card \(card) is \(gap(rail, card, atEnd: atEnd)) from its place")
    }
    func swipe(_ rail: String, until card: Int) {
      for _ in 0..<12 where abs(gap(rail, card, atEnd: true)) >= 1 {
        app.scrollViews[rail].swipeRight(velocity: .fast)
      }
      rests("at its end", rail, card, atEnd: true)
    }
    for (rail, travel) in [("plain", 840.0), ("snapped", 2640), ("pager", 3240)] {
      rests("at its start", rail, 0)
      XCTAssertEqual(offset(rail), 0, "\(rail) at its start")
      swipe(rail, until: 9)
      XCTAssertEqual(offset(rail), -travel, accuracy: 1, "\(rail) at its end")
    }
    rests("with scrollLeft", "placed", 2)
    rests("with scroll-start", "ended", 9, atEnd: true)
    // More cards leave the reader where they are.
    app.buttons["More"].tap()
    XCTAssertTrue(app.staticTexts["plain 14"].waitForExistence(timeout: 5))
    rests("after more cards", "plain", 9, atEnd: true)
    swipe("plain", until: 14)
    // Two cards fit, so nothing scrolls. More cards then continue to the left again.
    for button in ["Fewer", "More"] {
      app.buttons[button].tap()
      rests("after \(button)", "plain", 0)
    }
  }

  func testPagerRests() throws { pager([]) }
  func testSeededPagerRestsBetweenPages() throws { pager(["--applier-seed", "pager-takes-sides"]) }

  /// On its side the phone has a safe area at both ends. Only full-width pages reach into it.
  private func pager(_ arguments: [String]) {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = arguments
    app.launch()
    defer {
      XCUIDevice.shared.orientation = .portrait
      app.terminate()
    }
    let pager = app.scrollViews["pager"].firstMatch
    XCTAssertTrue(pager.waitForExistence(timeout: 10))
    XCUIDevice.shared.orientation = .landscapeLeft
    func place(_ label: String) -> CGFloat { app.staticTexts[label].frame.minX }
    let turned = NSPredicate { _, _ in place("cards 0") > 20 }
    let arrival = XCTNSPredicateExpectation(predicate: turned, object: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [arrival], timeout: 10), .completed, "no safe area")
    for name in ["authored", "tall"] {
      XCTAssertEqual(place("\(name) 0"), place("cards 0"), accuracy: 1, "\(name) lost its inset")
    }
    // A layout can make a pager of a strip, and the other way round.
    for start in [0, place("cards 0")] {
      app.buttons["Turn"].tap()
      let moved = NSPredicate { _, _ in abs(place("turning 0") - start) < 1 }
      let arrival = XCTNSPredicateExpectation(predicate: moved, object: nil)
      let outcome = XCTWaiter.wait(for: [arrival], timeout: 5)
      XCTAssertEqual(outcome, .completed, "turned to \(place("turning 0")), not \(start)")
    }
    for page in 1...3 {
      let (at, rest) = (app.staticTexts["at"], Double(page) * app.frame.width)
      pager.swipeLeft()
      let rests = NSPredicate { _, _ in self.numbers(at.label) == [rest] }
      let arrival = XCTNSPredicateExpectation(predicate: rests, object: nil)
      let outcome = XCTWaiter.wait(for: [arrival], timeout: 5)
      XCTAssertEqual(outcome, .completed, "the pager rests between two pages: \(at.label)")
      XCTAssertEqual(place("pager \(page)"), 0, accuracy: 1)
    }
  }

  func testPagerKeepsItsPage() { turnedPager([]) }
  func testSeededPagerLosesItsPage() { turnedPager(["--applier-seed", "snap-forgets-stop"]) }

  /// A turn of the phone resizes the pages. The page on screen stays there.
  private func turnedPager(_ arguments: [String]) {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launchArguments = arguments
    app.launch()
    defer {
      XCUIDevice.shared.orientation = .portrait
      app.terminate()
    }
    XCTAssertTrue(app.scrollViews["pager"].waitForExistence(timeout: 10))
    func rests(_ what: String) {
      // The middle of the page, and of the card, is the middle of the screen.
      for (rail, card) in [("pager", 2), ("cards", 2), ("mirrored", 2)] {
        let (port, label) = (app.scrollViews[rail], app.staticTexts["\(rail) \(card)"])
        func start() -> CGFloat {
          let width = rail == "cards" ? 0.6 * port.frame.width : port.frame.width
          let left = port.frame.midX - width / 2
          return rail == "mirrored" ? label.frame.maxX - left - width : label.frame.minX - left
        }
        let there = NSPredicate { _, _ in label.exists && abs(start()) < 1 }
        let arrival = XCTNSPredicateExpectation(predicate: there, object: nil)
        XCTAssertEqual(
          XCTWaiter.wait(for: [arrival], timeout: 5), .completed,
          "\(rail) \(what): its page is \(start()) from its place")
      }
    }
    for _ in 0..<2 {
      app.scrollViews["pager"].swipeLeft()
      app.scrollViews["cards"].swipeLeft()
      app.scrollViews["mirrored"].swipeRight()
    }
    rests("after two swipes")
    for (what, orientation) in [
      ("on its side", UIDeviceOrientation.landscapeLeft), ("upright again", .portrait),
    ] {
      let width = app.frame.width
      XCUIDevice.shared.orientation = orientation
      let turned = NSPredicate { _, _ in app.frame.width != width }
      _ = XCTWaiter.wait(
        for: [XCTNSPredicateExpectation(predicate: turned, object: nil)], timeout: 10)
      rests(what)
      // On its side the strip ends beside the camera, and a page is as wide as the strip.
      let page = app.scrollViews["pager"].frame.width
      XCTAssertEqual(numbers(app.staticTexts["at"].label), [2 * page], what)
    }
    // A page that arrives in front of it does not take its place.
    let page = app.scrollViews["pager"].frame.width
    app.buttons["Before"].tap()
    rests("after a page before it")
    // A small change can round to the old offset. The next one must still follow the page.
    app.buttons["Grow"].tap()
    XCTAssertTrue(app.staticTexts["gap 0.5"].waitForExistence(timeout: 5))
    app.buttons["Grow"].tap()
    rests("after the gap grows")
    XCTAssertEqual(numbers(app.staticTexts["at"].label), [3 * page + 40])
    app.buttons["Remove"].tap()
    rests("after the gap and the preceding page leave")
    XCTAssertEqual(numbers(app.staticTexts["at"].label), [2 * page])
    // A page that arrives during a turn ends it at the page it turned to. The finger lifts before
    // the middle of the page, where that page arrives.
    app.buttons["Join"].tap()
    let pager = app.scrollViews["pager"]
    let start = pager.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.5))
    let end = pager.coordinate(withNormalizedOffset: CGVector(dx: 0.35, dy: 0.5))
    start.press(forDuration: 0.01, thenDragTo: end, withVelocity: .fast, thenHoldForDuration: 0)
    let ended = NSPredicate { _, _ in app.staticTexts["ends"].label == "ends 1, joins at 0" }
    let turn = XCTNSPredicateExpectation(predicate: ended, object: nil)
    XCTAssertEqual(
      XCTWaiter.wait(for: [turn], timeout: 5), .completed,
      "a page during a turn: \(app.staticTexts["ends"].label)")
    func showsPage(_ number: Int, _ what: String) {
      let label = app.staticTexts["pager \(number)"]
      let there = NSPredicate { _, _ in
        label.exists && abs(label.frame.minX - pager.frame.minX) < 1
      }
      let arrival = XCTNSPredicateExpectation(predicate: there, object: nil)
      XCTAssertEqual(XCTWaiter.wait(for: [arrival], timeout: 5), .completed, what)
    }
    showsPage(3, "a page during a turn moved the pager")
    // A scrollLeft write wins over following the page when the gap changes with it.
    app.buttons["Jump"].tap()
    showsPage(-1, "the pager ignored scrollLeft")
    XCTAssertEqual(numbers(app.staticTexts["at"].label), [40])
  }

  func testScrollZoom() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    continueAfterFailure = false
    let photo = app.descendants(matching: .any)["label"]
    XCTAssertTrue(photo.waitForExistence(timeout: 10), app.debugDescription)
    let port = photo.frame
    XCTAssertEqual(port.size, CGSize(width: 300, height: 200))
    let corner = app.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: port.minX + 30, dy: port.minY + 20))
    photo.pinch(withScale: 2.2, velocity: 1)
    XCTAssertEqual(photo.frame.width, 660, accuracy: 75, app.debugDescription)
    XCTAssertEqual(photo.frame.height / photo.frame.width, 2 / 3, accuracy: 0.01)
    corner.doubleTap()
    XCTAssertEqual(photo.frame, port)
    corner.doubleTap()
    let enlarged = photo.frame
    XCTAssertEqual(enlarged.width, 600, accuracy: 1)
    XCTAssertEqual(enlarged.minX, port.minX - 30, accuracy: 2)
    XCTAssertEqual(enlarged.minY, port.minY - 20, accuracy: 2)
    app.buttons["Change"].tap()
    XCTAssertEqual(photo.frame, port)
    let start = corner.withOffset(CGVector(dx: 230, dy: 80))
    func turn() {
      start.press(
        forDuration: 0.05, thenDragTo: corner.withOffset(CGVector(dx: 0, dy: 80)),
        withVelocity: .fast, thenHoldForDuration: 0)
    }
    corner.doubleTap()
    turn()
    XCTAssertEqual(photo.frame.maxX, port.maxX, accuracy: 2)
    turn()
    let small = app.descendants(matching: .any)["small"]
    XCTAssertEqual(small.frame, port.insetBy(dx: 90, dy: 60))
    small.doubleTap()
    XCTAssertEqual(small.frame, port.insetBy(dx: 90, dy: 60))
    small.swipeRight()
    XCTAssertEqual(photo.frame.maxX, port.maxX, accuracy: 2)
    corner.doubleTap()
    turn()
    XCTAssertEqual(small.frame, port.insetBy(dx: 90, dy: 60))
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
    try drag("Pan", [CGVector(dx: 7, dy: 0)])
    expect("short movement on a nested button", [6: 1])
    try drag("Pan", [CGVector(dx: 60, dy: 0)])
    expect("pan", [4: 1])
    let panned = app.staticTexts["panned"]
    XCTAssertEqual(numbers(panned.label).first, 0, panned.label)
    // The pan that begins keeps the drag through a change of course.
    try drag("Pan", [y(60), CGVector(dx: 60, dy: 60)])
    expect("pan down, then across", [4: 1])
    let travel = numbers(panned.label)
    XCTAssertEqual(travel.first, 1, panned.label)
    XCTAssertEqual(travel[1], 60, accuracy: 2, panned.label)
    XCTAssertTrue((1...30).contains(travel[2]), panned.label)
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

  func testFlashcard() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let (show, plain) = (app.buttons["Show answer"], app.buttons["Plain"])
    XCTAssertTrue(show.waitForExistence(timeout: 10))
    let (card, totals) = (show.frame, app.staticTexts["totals"])
    var before = [0.0, 0, 0]
    /// The changes of the answers shown and the two grades.
    func expect(_ name: String, _ changes: [Double]) {
      let after = zip(before, changes).map(+)
      let arrived = NSPredicate { _, _ in
        self.numbers(totals.label) == after && abs(show.frame.minX - card.minX) < 0.5
      }
      let outcome = XCTWaiter.wait(
        for: [XCTNSPredicateExpectation(predicate: arrived, object: nil)], timeout: 4)
      XCTAssertEqual(outcome, .completed, "\(name): \(totals.label), expected \(after)")
      before = after
    }
    func drag(_ button: XCUIElement, _ offsets: [CGFloat]) throws {
      let start = CGPoint(x: button.frame.midX, y: button.frame.midY)
      let path = offsets.enumerated().map { index, dx in
        (CGPoint(x: start.x + dx, y: start.y), 0.3 * Double(index + 1))
      }
      try touches([[(start, 0)] + path])
    }
    show.tap()
    expect("tap", [1, 0, 0])
    try drag(show, [40])
    expect("short of the knee", [1, 0, 0])
    try drag(show, [40, 0])
    expect("short of the knee and back", [1, 0, 0])
    for side: CGFloat in [1, -1] {
      try drag(show, [90 * side, 20 * side])
      expect("past the knee and back to 20 on side \(side)", [0, 0, 0])
      try drag(show, [90 * side])
      expect("released past the knee on side \(side)", side > 0 ? [0, 1, 0] : [0, 0, 1])
    }
    show.tap()
    expect("tap after the drags", [1, 0, 0])
    try drag(plain, [90, 20])
    expect("back to 20 without the option", [1, 0, 0])
  }

  func testTextAreaDismissal() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let editor = app.textViews.firstMatch
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(editor.waitForExistence(timeout: 10))
    let done = app.toolbars.buttons["Done"]
    for (lines, marker) in [(0, "7"), (48, "8")] {
      editor.tap()
      XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
      XCTAssertTrue(done.waitForExistence(timeout: 5))
      app.typeText(String(repeating: "1\n", count: lines) + marker)
      let value = try XCTUnwrap(editor.value as? String)
      XCTAssertEqual(value.filter { $0 == "\n" }.count, lines)
      XCTAssertTrue(value.contains(marker))

      let frame = keyboard.frame
      let start = CGPoint(x: editor.frame.midX, y: frame.minY - 130)
      let partial = CGPoint(x: start.x, y: frame.minY + frame.height * 0.42)
      try touches([[(start, 0), (partial, 0.45), (start, 0.9)]])
      XCTAssertTrue(keyboard.exists)
      XCTAssertTrue(done.isHittable)
      app.typeText("2")
      XCTAssertEqual(
        editor.value as? String, value.replacingOccurrences(of: marker, with: marker + "2"))

      let end = CGPoint(x: start.x, y: frame.maxY - 14)
      try touches([[(start, 0), (end, 0.45)]])
      XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
      XCTAssertFalse(done.exists)
      print("UIKIT FIELD dismissal lines=\(lines + 1)")
    }
    editor.tap()
    XCTAssertTrue(done.waitForExistence(timeout: 5))
    app.textFields.firstMatch.tap()
    XCTAssertTrue(done.waitForNonExistence(timeout: 5))
    XCTAssertTrue(keyboard.exists)
    editor.tap()
    XCTAssertTrue(done.waitForExistence(timeout: 5))
    let value = editor.value as? String
    done.tap()
    XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
    XCTAssertEqual(editor.value as? String, value)
  }

  func testListMenu() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    continueAfterFailure = false
    let b = app.staticTexts["B"]
    XCTAssertTrue(b.waitForExistence(timeout: 5))
    let closed = b.frame.minX
    func swipe(_ target: XCUIElement) -> XCUICoordinate {
      let start = app.coordinate(withNormalizedOffset: .zero).withOffset(
        CGVector(dx: app.frame.width - 62, dy: target.frame.midY))
      start.press(
        forDuration: 0, thenDragTo: start.withOffset(CGVector(dx: -272, dy: 0)),
        withVelocity: 860, thenHoldForDuration: 0)
      return start
    }
    let tap = swipe(b)
    XCTAssertTrue(app.staticTexts["Archived [-]"].exists)
    let revealed = NSPredicate { _, _ in b.frame.minX < closed - 60 }
    let arrival = XCTNSPredicateExpectation(predicate: revealed, object: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [arrival], timeout: 5), .completed, app.debugDescription)
    // Only the symbol has the button tint on the trailing half of the row.
    let shot = XCUIScreen.main.screenshot()
    let y = b.frame.midY
    let symbol = try stride(from: app.frame.midX, to: app.frame.maxX, by: 1).contains { x in
      let rgb = try pixel(CGPoint(x: x, y: y), of: shot)
      return Int(rgb[2]) - Int(rgb[0]) > 80
    }
    XCTAssertTrue(symbol, "The revealed Archive button lost its symbol")
    tap.tap()
    XCTAssertTrue(
      app.staticTexts["Archived [B]"].waitForExistence(timeout: 4), app.debugDescription)
    for (row, title, keys) in [("D", "Clear all", "D"), ("B", "Clear 3 Items", "A,B,C")] {
      app.staticTexts[row].press(forDuration: 1)
      let archive = app.buttons["Archive"].firstMatch
      XCTAssertTrue(archive.wait(for: \.isHittable, toEqual: true, timeout: 4))
      XCTAssertEqual(app.buttons["Rename"].exists, row == "D")
      XCTAssertEqual(app.buttons[title].firstMatch.isEnabled, row == "D")
      archive.tap()
      XCTAssertTrue(app.staticTexts["Archived [\(keys)]"].waitForExistence(timeout: 4))
    }
    app.buttons["Clear"].tap()
    b.press(forDuration: 1)
    let delete = app.buttons["Delete"].firstMatch
    XCTAssertTrue(delete.wait(for: \.isHittable, toEqual: true, timeout: 4))
    delete.tap()
    let alert = app.alerts["Delete B?"]
    XCTAssertTrue(alert.waitForExistence(timeout: 4))
    XCTAssertEqual(app.alerts.count, 1)
    alert.buttons["Cancel"].tap()
    XCTAssertTrue(alert.waitForNonExistence(timeout: 4))
    XCTAssertTrue(b.exists)
    app.buttons["Lock"].tap()
    let d = app.staticTexts["D"]
    _ = swipe(d)
    XCTAssertEqual(d.frame.minX, closed, accuracy: 1)
    d.press(forDuration: 1)
    let archive = app.buttons["Archive"].firstMatch
    XCTAssertTrue(archive.waitForExistence(timeout: 4))
    XCTAssertFalse(archive.isEnabled)
  }

  func testOneKey() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    func expect(_ value: String) {
      XCTAssertTrue(app.staticTexts[value].waitForExistence(timeout: 4), value)
    }
    let (a, b, c) = (app.buttons["A"], app.buttons["B"], app.buttons["C"])
    expect("To [-]")
    let edge = a.frame.minX
    a.tap()
    expect("To [A]")
    b.tap()
    expect("To [B]")
    XCTAssertTrue(b.isSelected && !a.isSelected && !c.isSelected)
    XCTAssertEqual(a.frame.minX, edge, accuracy: 0.5, "a single selection has no circles")
    b.tap()
    app.buttons["Insert"].tap()
    XCTAssertTrue(app.buttons["new"].waitForExistence(timeout: 4))
    expect("To [B]")
    XCTAssertTrue(b.isSelected && !app.buttons["new"].isSelected)
    app.buttons["Drop"].tap()
    expect("To [-]")
    c.tap()
    expect("To [C]")
    app.buttons["Clear"].tap()
    expect("To [-]")
    XCTAssertFalse(c.isSelected)
    expect("Opened [-]")
  }

  // The row under the list is red, down to its lower edge.
  func testDockedField() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let field = app.textViews["Message"]
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 10))
    field.tap()
    XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
    let keys = keyboard.frame
    let start = CGPoint(x: keys.midX, y: keys.minY - 220)
    for (part, end) in [(0.3, start.y), (0.5, start.y), (0.7, keys.maxY - 14)] {
      let held = CGPoint(x: start.x, y: keys.minY + keys.height * part)
      // `touches` returns when the finger lifts, so take the picture beside it.
      var picture: XCUIScreenshot?
      let taken = DispatchSemaphore(value: 0)
      DispatchQueue.global().asyncAfter(deadline: .now() + 1.5) {
        picture = XCUIScreen.main.screenshot()
        taken.signal()
      }
      try touches([
        [(start, 0), (held, 0.5), (held, 3), (CGPoint(x: start.x, y: end), 3.4)]
      ])
      XCTAssertEqual(taken.wait(timeout: .now() + 5), .success)
      // UIKit holds the top of the keyboard at the finger.
      let color = try pixel(CGPoint(x: held.x, y: held.y - 5), of: XCTUnwrap(picture))
      XCTAssertTrue(
        color[0] > 200 && color[1] < 60 && color[2] < 60,
        "the field left the keyboard at \(held.y): \(color)")
    }
    XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
  }

  // The card is blue on white. Its own mark is white and shows a swipe right. The mark below it is
  // black and shows a swipe left.
  func testDragTimeline() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let card = app.descendants(matching: .any)["Card"].firstMatch
    XCTAssertTrue(card.waitForExistence(timeout: 10))
    let rest = card.frame
    let start = CGPoint(x: rest.midX, y: rest.minY + 20)
    for finger in [0.0, 24, 44, 60, -40] {
      var picture: XCUIScreenshot?
      let taken = DispatchSemaphore(value: 0)
      DispatchQueue.global().asyncAfter(deadline: .now() + 1.5) {
        picture = XCUIScreen.main.screenshot()
        taken.signal()
      }
      let held = CGPoint(x: start.x + finger, y: start.y)
      // Lifting where the drag began grades nothing.
      try touches([[(start, 0), (held, 0.5), (held, 3), (start, 3.5), (start, 3.8)]])
      XCTAssertEqual(taken.wait(timeout: .now() + 5), .success)
      let shot = try XCTUnwrap(picture)
      func red(_ x: Double, _ y: Double) throws -> Double {
        Double(try pixel(CGPoint(x: x, y: y), of: shot)[0]) / 255
      }
      // The gesture keeps the first points of a drag for itself, so read where the card is.
      let edge = try stride(from: rest.minX - 80, to: rest.maxX, by: 1.0 / 3).first {
        try red($0, start.y) < 0.5
      }
      let moved = try XCTUnwrap(edge) - rest.minX
      XCTAssertTrue(abs(moved) <= abs(finger) + 1, "the card is at \(moved)")
      XCTAssertEqual(finger != 0, abs(moved) > 8, "the card is at \(moved)")
      let good = try red(rest.minX + 100 + moved, rest.minY + 80)
      let again = 1 - (try red(rest.minX - 90, rest.minY + 210))
      XCTAssertEqual(good, min(max(moved / 64, 0), 1), accuracy: 0.03, "right at \(moved)")
      XCTAssertEqual(again, min(max(-moved / 64, 0), 1), accuracy: 0.03, "left at \(moved)")
      print("UIKIT FIELD drag timeline moved=\(moved) right=\(good) left=\(again)")
      XCTAssertTrue(app.staticTexts["Graded none"].exists, "a drag that came back graded the card")
    }
    let shot = XCUIScreen.main.screenshot()
    let mark = try pixel(CGPoint(x: rest.minX + 100, y: rest.minY + 80), of: shot)
    XCTAssertLessThan(mark[0], 8, "the mark stayed after the drag")
    let end = CGPoint(x: start.x + 110, y: start.y)
    try touches([[(start, 0), (end, 0.4), (end, 0.6)]])
    XCTAssertTrue(app.staticTexts["Graded Good"].waitForExistence(timeout: 5))
  }

  /// One drag starts on a grip that also listens for `pointerdown`. The other scrolls its own row
  /// out of the list.
  func testLongOrder() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let moved = app.staticTexts["moved"]
    let first = app.descendants(matching: .any)["grip-r1"]
    let third = app.descendants(matching: .any)["grip-r3"]
    XCTAssertTrue(third.waitForExistence(timeout: 10), app.debugDescription)
    let start = CGPoint(x: third.frame.midX, y: third.frame.midY)
    let below = CGPoint(x: start.x, y: start.y + 120)
    try touches([[(start, 0), (below, 0.4), (below, 0.7)]])
    let listened = moved.wait(for: \.label, toEqual: "r3 at 5, 1 downs", timeout: 5)
    XCTAssertTrue(listened, "a grip with pointerdown: \(moved.label)")
    let top = CGPoint(x: first.frame.midX, y: first.frame.midY)
    let edge = CGPoint(x: top.x, y: app.frame.maxY - 45)
    try touches([[(top, 0), (edge, 0.5), (edge, 8)]])
    let far = NSPredicate(format: "label MATCHES 'r1 at [0-9]{2,3}, 1 downs'")
    let landed = XCTNSPredicateExpectation(predicate: far, object: moved)
    XCTAssertEqual(XCTWaiter.wait(for: [landed], timeout: 5), .completed, "\(moved.label)")
    let at = Int(moved.label.split(separator: " ")[2].dropLast()) ?? 0
    XCTAssertGreaterThan(at, 45, "the drag ended after \(at) rows")
  }

  private func pixel(_ point: CGPoint, of picture: XCUIScreenshot) throws -> [UInt8] {
    let scale = picture.image.scale
    let place = CGRect(x: point.x * scale, y: point.y * scale, width: 1, height: 1)
    let dot = try XCTUnwrap(picture.image.cgImage?.cropping(to: place))
    let context = try XCTUnwrap(
      CGContext(
        data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    context.draw(dot, in: CGRect(x: 0, y: 0, width: 1, height: 1))
    let bytes = try XCTUnwrap(context.data)
    return (0..<3).map { bytes.load(fromByteOffset: $0, as: UInt8.self) }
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
    func sweep(_ from: CGFloat, _ to: CGFloat, hold: Double = 0) throws {
      try touches(
        [-24.0, 24.0].map { offset in
          let x = first.midX + offset
          let end = CGPoint(x: x, y: to)
          return [(CGPoint(x: x, y: from), 0), (end, 0.4), (end, 0.4 + hold)]
        })
    }
    try sweep(first.midY, last.midY)
    expect("Selected [new,A,B]")
    XCTAssertTrue(a.isSelected && b.isSelected)
    try sweep(last.midY, first.midY)
    expect("Selected []")
    expect("Opened [B]")
    // Fingers that rest near the bottom edge select more rows than the list can show.
    let list = app.descendants(matching: .any)["cards"].frame
    try sweep(first.midY, list.maxY - 6, hold: 3)
    let label = NSPredicate(format: "label BEGINSWITH 'Selected [new,A,B,'")
    let held = app.staticTexts.matching(label)
    XCTAssertTrue(held.firstMatch.waitForExistence(timeout: 4))
    let keys = held.firstMatch.label.split(separator: ",")
    XCTAssertGreaterThan(keys.count, 20)
    XCTAssertEqual(keys.dropFirst(3).first, "Card 3")
    XCTAssertEqual(keys.last, Substring("Card \(keys.count - 1)]"))
    app.buttons["Select"].tap()
    expect("Selected []")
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

extension Observe {
  func testRightToLeftWindow() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    func check(_ x: Int, _ key: Int) {
      let offset = app.staticTexts["offset"]
      XCTAssertTrue(offset.wait(for: \.label, toEqual: "Offset \(x)", timeout: 10), offset.label)
      let card = app.staticTexts["Card \(key)"]
      XCTAssertTrue(card.waitForExistence(timeout: 5))
      XCTAssertTrue(card.isHittable)
      XCTAssertEqual(card.frame.maxX, app.scrollViews["shelf"].frame.maxX, accuracy: 1)
    }
    check(0, 0)
    app.buttons["jump"].tap()
    check(-79800, 700)
    app.buttons["insert"].tap()
    check(-79914, 700)
    app.buttons["wider"].tap()
    check(-114964, 700)
    app.buttons["step"].tap()
    check(-115128, 701)
    app.buttons["open"].tap()
    app.buttons["return"].tap()
    check(-115128, 701)
  }
}
