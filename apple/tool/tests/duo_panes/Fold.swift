import XCTest

final class Fold: XCTestCase {
  @MainActor private let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")

  @MainActor private func pose(_ name: String, angle: Double, _ side: UIDeviceOrientation) {
    fold(angle, side)
    // The hinge setter can return while the button is still moving to the other display.
    let ask = app.buttons["Ask"]
    rest(ask)
    ask.tap()
    print("DUO \(name) \(app.frame) \(texts())")
  }

  @MainActor private func fold(_ angle: Double, _ side: UIDeviceOrientation) {
    XCUIDevice.shared.orientation = side
    guard let hinge = XCUIDevice.shared.hinge else { return XCTFail("Requires an iPhone Duo") }
    hinge.angle = angle * .pi / 180
  }

  @MainActor private func texts() -> String {
    ["UIKit", "Words", "Lines", "Notes"].compactMap { start in
      let found = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "\(start) "))
      return found.count > 0 ? found.firstMatch.label : nil
    }.joined(separator: " / ")
  }

  /// The frame that UIKit itself gives for `name` on this page.
  @MainActor private func fact(_ name: String) -> CGRect {
    let facts = texts().components(separatedBy: "\(name) ").dropFirst().first ?? ""
    let numbers = facts.prefix { $0 != ";" }.split(separator: " ").compactMap { Double($0) }
    guard numbers.count == 4 else { return .null }
    return CGRect(x: numbers[0], y: numbers[1], width: numbers[2], height: numbers[3])
  }

  @MainActor private func check(_ row: String, _ frame: CGRect, _ sides: CGRect, _ pose: String) {
    print("DUO   \(row) \(frame)")
    XCTAssertEqual(frame.minX, sides.minX, accuracy: 1, "\(row) \(pose)")
    XCTAssertEqual(frame.maxX, sides.maxX, accuracy: 1, "\(row) \(pose)")
  }

  /// Wait for the element to settle after a swipe or a change of display.
  @MainActor private func rest(_ element: XCUIElement) {
    var last = CGRect.null
    let still = XCTNSPredicateExpectation(
      predicate: NSPredicate { _, _ in
        MainActor.assumeIsolated {
          let frame = element.frame
          defer { last = frame }
          return !frame.isEmpty && frame == last
        }
      }, object: nil)
    wait(for: [still], timeout: 10)
  }

  /// The two panes as UIKit places them: the axis of the split, and the frame of each one shown.
  @MainActor private func panes() -> [(axis: String, frame: CGRect?)] {
    let facts = texts().components(separatedBy: " / ").first ?? ""
    return facts.components(separatedBy: "; ").last?.components(separatedBy: " | ").map { pane in
      let words = pane.split(separator: " ")
      let n = words.dropFirst(2).compactMap { Double($0) }
      let axis = words.first { $0.hasPrefix("axis") }.map(String.init) ?? ""
      let shown = n.count == 4 && !words.contains("hidden")
      return (axis, shown ? CGRect(x: n[0], y: n[1], width: n[2], height: n[3]) : nil)
    } ?? []
  }

  /// How far line 9 of a pane stands below the top of the pane.
  @MainActor private func line(_ row: String, _ pane: Int) -> CGFloat {
    let pair = panes()
    guard pair.count == 2, let frame = pair[pane].frame else {
      XCTFail("Missing pane for \(row)")
      return .infinity
    }
    return app.staticTexts[row].frame.minY - frame.minY
  }

  @MainActor func testFixedPad() throws {
    // Leave the hinge flat throughout the test. The outer display hides the list in landscape.
    fold(180, .portrait)
    try drawOnPad(folding: false)
  }

  @MainActor func testFoldedPad() throws {
    try drawOnPad(folding: true)
  }

  @MainActor private func drawOnPad(folding: Bool) throws {
    app.launch()
    app.buttons["Pad"].tap()
    let ink = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Ink '")).firstMatch
    var mark = "Ink 0"
    var offset: CGFloat?
    for side in [UIDeviceOrientation.portrait, .landscapeLeft, .portrait] {
      if folding {
        pose("Pad", angle: 110, side)
      } else {
        XCUIDevice.shared.orientation = side
        rest(app.buttons["Ask"])
        app.buttons["Ask"].tap()
      }
      let pair = panes()
      XCTAssertEqual(pair.count, 2)
      let pad = try XCTUnwrap(pair.first?.frame)
      let list = try XCTUnwrap(pair.last?.frame)
      XCTAssertFalse(pad.intersects(list))
      XCTAssertEqual(ink.label, mark)
      if offset == nil {
        app.staticTexts["Example 4"].swipeUp(velocity: .slow)
        rest(app.staticTexts["Example 9"])
        offset = line("Example 9", 1)
        XCTAssertLessThan(try XCTUnwrap(offset), 340)
      }
      let origin = app.windows.firstMatch.coordinate(withNormalizedOffset: .zero)
      let start = origin.withOffset(CGVector(dx: pad.midX, dy: pad.midY))
      start.press(forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: 20, dy: -60)))
      rest(ink)
      XCTAssertNotEqual(ink.label, mark)
      mark = ink.label
      XCTAssertEqual(line("Example 9", 1), try XCTUnwrap(offset), accuracy: 1)
    }
  }

  /// An overlay divides in the folds that it names. In every other pose the words lie over the
  /// notes, which have no element then and come back at the same line.
  @MainActor func testPanes() {
    app.launch()
    for _ in 0..<12 { app.buttons["More"].tap() }
    var read: [String: CGFloat] = [:]
    for (layout, folds) in [
      ("Overlay", ["book", "laptop"]), ("Side", ["book"]), ("Stack", ["laptop"]),
    ] {
      app.buttons[layout].tap()
      for (name, angle, side) in Self.poses {
        pose("\(layout) \(name)", angle: angle, side)
        let (at, apart) = ("\(layout) \(name)", folds.contains(name))
        XCTAssertTrue(texts().contains("Words \(apart ? "beside none" : "in front")"), at)
        XCTAssertTrue(texts().contains("Notes beside none"), at)
        XCTAssertEqual(app.staticTexts["Note 9"].exists, apart, at)
        for (pane, row) in ["Word 9", "Note 9"].enumerated() where apart || pane == 0 {
          if read[row] == nil {
            app.staticTexts[row.replacingOccurrences(of: "9", with: "6")].swipeUp(velocity: .slow)
            rest(app.staticTexts[row])
            read[row] = line(row, pane)
            XCTAssertLessThan(line(row, pane), 340, "\(row) did not scroll")
          }
          XCTAssertEqual(line(row, pane), read[row]!, accuracy: 1, "\(row) \(at)")
        }
      }
    }
  }

  /// What the first pane paints decides whether the second shows behind it. A box in a pane that
  /// has no view of its own reads the place of the pane.
  @MainActor func testLooks() {
    app.launch()
    app.buttons["Overlay"].tap()
    for (look, shows) in [("System", false), ("Faded", true), ("Round", false)] {
      app.buttons[look].tap()
      pose(look, angle: 0, .portrait)
      XCTAssertTrue(texts().contains("Lines in front"), look)
      XCTAssertEqual(app.staticTexts["Note 1"].exists, shows, look)
    }
    pose("Lines book", angle: 110, .portrait)
    XCTAssertTrue(texts().contains("Lines beside none"))
  }

  /// A pane in front that paints nothing shows the player behind it and leaves it the touches. The
  /// strip grows in a fold, and the player keeps its count.
  @MainActor func testStripOverPlayer() {
    app.launch()
    app.buttons["Overlay"].tap()
    app.buttons["Glass"].tap()
    for (plays, (name, angle, side)) in Self.poses.enumerated() {
      pose("Glass \(name)", angle: angle, side)
      let apart = name == "book" || name == "laptop"
      let strip = app.buttons[apart ? "Whole transcript" : "Strip over the player"]
      XCTAssertTrue(strip.exists && strip.isHittable, name)
      let player = app.buttons["Played \(plays)"]
      XCTAssertTrue(player.exists, name)
      player.tap()
      XCTAssertTrue(app.buttons["Played \(plays + 1)"].exists, name)
    }
  }

  @MainActor func testOverlayEdges() throws {
    app.launch()
    pose("Flat", angle: 180, .portrait)
    app.buttons["Edges"].tap()
    app.buttons["Glass"].tap()
    app.buttons["Played 0"].tap()
    for (name, angle, side) in [
      ("Book", 110.0, UIDeviceOrientation.portrait), ("Laptop", 110, .landscapeLeft),
      ("Mirrored", 110, .portrait), ("Unfolded", 180, .portrait),
    ] {
      if name == "Mirrored" { app.buttons["Mirror"].tap() }
      pose(name, angle: angle, side)
      let pair = panes()
      XCTAssertEqual(pair.count, 2)
      let controls = try XCTUnwrap(pair.first?.frame)
      let player = try XCTUnwrap(pair.last?.frame)
      XCTAssertTrue(texts().contains("retained true"), name)
      XCTAssertTrue(app.buttons["Played 1"].isHittable, name)
      // On the open Duo the interface is landscape in book posture and portrait in laptop posture.
      switch name {
      case "Book": XCTAssertGreaterThanOrEqual(controls.minX, player.maxX)
      case "Laptop": XCTAssertGreaterThanOrEqual(controls.minY, player.maxY)
      case "Mirrored": XCTAssertLessThanOrEqual(controls.maxX, player.minX)
      default: XCTAssertEqual(controls, player)
      }
    }
  }

  /// The second pane is as high as its content where UIKit stacks the panes, and UIKit chooses the
  /// axis that a split without a fitted pane has.
  @MainActor func testFit() {
    app.launch()
    var (rows, stacked) = (3.0, 0)
    for (name, angle, side) in Self.poses {
      app.buttons["Split"].tap()
      pose("Split \(name)", angle: angle, side)
      let split = panes()
      app.buttons["Fit"].tap()
      if name == "book" {
        app.buttons["More"].tap()
        rows = 6
      }
      pose("Fit \(name)", angle: angle, side)
      let fit = panes()
      XCTAssertEqual(fit.map { $0.frame == nil }, split.map { $0.frame == nil }, name)
      XCTAssertEqual(
        fit.compactMap { $0.frame == nil ? nil : $0.axis },
        split.compactMap { $0.frame == nil ? nil : $0.axis }, name)
      guard fit.count == 2 else { return XCTFail("Missing panes in \(name)") }
      if fit[1].axis == "axis2", let notes = fit[1].frame {
        XCTAssertEqual(notes.height, rows * 40, accuracy: 1, name)
        stacked += 1
      }
    }
    XCTAssertGreaterThan(stacked, 1)
  }

  /// The simulator can drop the first hardware key after a launch or a fold, so send one that
  /// nothing hears first.
  @MainActor private func chord(_ key: String) {
    app.typeKey("y", modifierFlags: .command)
    app.typeKey(key, modifierFlags: .command)
  }

  @MainActor func testShortcuts() {
    app.launch()
    app.buttons["Keys"].tap()
    var grades = 0
    var checks = 0
    for (name, angle) in [("open", 180.0), ("closed", 0.0), ("reopened", 180.0)] {
      pose(name, angle: angle, .landscapeLeft)
      let visible = angle != 0
      XCTAssertEqual(panes().map { $0.frame != nil }, [true, visible], name)
      XCTAssertEqual(app.buttons["Grade"].exists, visible, name)
      // The primary hears the next shortcut even when the secondary is hidden.
      func check(_ input: String) {
        checks += 1
        if visible { grades += 1 }
        XCTAssertTrue(app.buttons["Checks \(checks)"].waitForExistence(timeout: 5))
        let count = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Grades '"))
        XCTAssertEqual(count.firstMatch.label, "Grades \(grades)", "\(name) \(input)")
      }
      chord("g")
      chord("j")
      check("Mod+G")
      app.buttons["Gamepad"].tap()
      check("GamepadA")
    }
  }

  /// UIKit shows a dialog outside the pane that declares it.
  @MainActor func testDialogShortcut() {
    app.launch()
    app.buttons["Keys"].tap()
    pose("Help open", angle: 180, .landscapeLeft)
    app.buttons["Help"].tap()
    XCTAssertTrue(app.buttons["Keep"].waitForExistence(timeout: 5))
    fold(0, .landscapeLeft)
    rest(app.windows.firstMatch)
    chord("k")
    chord("d")
    pose("Help closed", angle: 0, .landscapeLeft)
    XCTAssertEqual(panes().map { $0.frame != nil }, [true, false])
    XCTAssertTrue(app.staticTexts["Kept 1"].exists)
  }

  @MainActor func testStrip() {
    app.launch()
    app.buttons["Strip"].tap()
    for (name, angle, side) in Self.poses {
      pose("Strip \(name)", angle: angle, side)
      let bar = fact("bar")
      let side = bar.width > bar.height ? "none" : bar.minX < 100 ? "leading" : "trailing"
      let strip = app.images["Strip \(side)"].frame
      check("Strip", strip, bar, name)
      XCTAssertEqual(strip.minY, bar.minY, accuracy: 1, name)
      XCTAssertEqual(strip.maxY, bar.maxY, accuracy: 1, name)
    }
  }

  /// One style keeps each row inside the page's margins, whatever lies between. A parent that is
  /// inset further than a margin decides alone, so the two never add up.
  @MainActor func testMargins() {
    app.launch()
    app.buttons["Margins"].tap()
    var turns = 0
    func awaitTurn() {
      turns += 1
      XCTAssertTrue(app.staticTexts["Turns \(turns)"].waitForExistence(timeout: 10))
    }
    for (name, angle, side) in Self.poses {
      pose("Margins \(name)", angle: angle, side)
      let margins = fact("margins")
      let inset = margins.intersection(fact("safe").insetBy(dx: 10, dy: 0))
      check("Whole", app.images["Whole"].frame, margins, name)
      check("Inset", app.images["Inset"].frame, inset, name)
      check("Scrolled", app.images["Scrolled"].frame, inset, name)
      app.images["First page"].swipeLeft(velocity: .fast)
      awaitTurn()
      check("Paged", app.images["Paged"].frame, margins, name)
      app.images["Paged"].swipeRight(velocity: .fast)
      awaitTurn()
      // A strip that nobody scrolled starts at its padding, also when a rotation changes it.
      let plain = fact("safe").minX + (name == "closed left" ? 0 : 20)
      for (row, x) in [("Strip start", margins.minX), ("Plain start", plain)] {
        let frame = app.images[row].frame
        check(row, frame, CGRect(x: x, y: 0, width: 300, height: 0), name)
      }
    }
  }

  private static let poses: [(String, Double, UIDeviceOrientation)] = [
    ("closed portrait", 0, .portrait),
    ("closed left", 0, .landscapeLeft),
    ("closed right", 0, .landscapeRight),
    ("open wide", 180, .portrait),
    ("book", 110, .portrait),
    ("open tall", 180, .landscapeLeft),
    ("laptop", 110, .landscapeLeft),
    ("open again", 180, .portrait),
    ("closed again", 0, .portrait),
  ]
}
