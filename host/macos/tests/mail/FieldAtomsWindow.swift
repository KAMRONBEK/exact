/// Moves a caret, deletes, undoes and composes around the pills of a field.
extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    // A release build drops the message of a failed precondition.
    var failures: [String] = []
    func check(_ holds: Bool, _ claim: @autoclosure () -> String, line: UInt = #line) {
      if !holds { failures.append("line \(line): \(claim())") }
    }
    window.appearance = NSAppearance(named: .aqua)
    func until(_ label: @autoclosure () -> String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label()) after \(failures)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    until("mount") { find("reset") != nil && find("field") != nil }
    window.layoutIfNeeded()
    let area = (host.views[find("field")!] as! SceneTextAreaScroll).textArea
    let source = area.string
    let (sam, kim) = ("[Sam](who:1)", "[Kim](who:2)")
    func at(_ text: String) -> NSRange { (area.string as NSString).range(of: text) }

    /// The pills TextKit has laid out, by the place of the first character of their source.
    func pills(_ field: SceneTextAreaView? = nil) -> [(Int, AtomPill)] {
      let content = (field ?? area).textContentStorage!
      var found: [(Int, AtomPill)] = []
      content.enumerateTextElements(from: nil) { element in
        guard let text = (element as? NSTextParagraph)?.attributedString,
          let start = element.elementRange?.location
        else { return true }
        let offset = content.offset(from: content.documentRange.location, to: start)
        for index in 0..<text.length {
          let pill = text.attribute(.attachment, at: index, effectiveRange: nil) as? AtomPill
          if let pill { found.append((offset + index, pill)) }
        }
        return true
      }
      return found
    }
    func labels(_ field: SceneTextAreaView? = nil) -> [String] { pills(field).map(\.1.label) }
    func edge(_ offset: Int) -> CGFloat {
      area.firstRect(forCharacterRange: NSRange(location: offset, length: 0), actualRange: nil).minX
    }
    func expect(_ range: NSRange, _ claim: String) {
      let live = area.selectedRange()
      check(live == range, "\(claim): \(live), not \(range)")
    }
    func caret(_ offset: Int) -> NSRange { NSRange(location: offset, length: 0) }
    func value() -> String {
      (host.views[find("value")!] as? SceneTextView)?.label?.text ?? ""
    }

    // A plain field draws its tokens, and every other character is text.
    let plain = (host.views[find("plain")!] as! SceneTextAreaScroll).textArea
    let (literal, ann) = (plain.string, NSRange(location: 6, length: 4))
    check(labels(plain) == ["Ann Lee", "Ann Lee"], "plain pills \(labels(plain))")
    check(window.makeFirstResponder(plain), "no focus in the plain field")
    plain.setSelectedRange(caret(literal.utf16.count))
    plain.insertText(" ", replacementRange: plain.selectedRange())
    check(labels(plain) == ["Ann Lee", "Ann Lee"], "after a space \(labels(plain))")
    until("the plain value") {
      (host.views[find("to")!] as? SceneTextView)?.label?.text == "\(literal) "
    }
    // AppKit undoes the edits of one event together.
    _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
    plain.setSelectedRange(caret(NSMaxRange(ann)))
    plain.deleteBackward(nil)
    check(plain.selectedRange() == ann, "Backspace selects \(plain.selectedRange())")
    plain.deleteBackward(nil)
    check(plain.string == "*Ask*  # [Sam](who:1) @ann ", "plain deletion \(plain.string)")
    plain.undo(nil)
    check(labels(plain).count == 2, "plain undo \(labels(plain)) in \(plain.string)")
    let said = plain.accessibilityValue() ?? ""
    check(said.hasPrefix("*Ask* Ann from home # [Sam](who:1)"), "plain speech \(said)")

    // A pill has its label's width and stands in the font around it. The field's own paragraph
    // keeps it, and a link that is no atom shows its source there.
    check(labels() == ["Sam Lee", "Kim"], "pills \(labels())")
    check(window.makeFirstResponder(area), "no focus")
    var pill = at(sam)
    area.setSelectedRange(caret(pill.location))
    until("the heading") { pills()[0].1.font.pointSize > area.authoredStyle!.font.pointSize }
    check(pills().map(\.0) == [pill.location, at(kim).location], "at \(pills().map(\.0))")
    // Its room is in em, so it grows with the heading.
    let insets = pills().map { ($0.1.room.inset - 1) / $0.1.font.pointSize }
    check(insets.allSatisfy { abs($0 - 0.3) < 0.001 }, "rooms of \(insets) em")
    let width = edge(NSMaxRange(pill)) - edge(pill.location)
    check(abs(width - pills()[0].1.width) < 1, "\(width), not \(pills()[0].1.width)")
    check(area.string == source && value() == source, "the value is not the source")

    // One arrow key passes a pill, and one more character goes on from there.
    area.moveRight(nil)
    expect(caret(NSMaxRange(pill)), "right over a pill")
    area.moveRight(nil)
    expect(caret(NSMaxRange(pill) + 1), "right from a pill")
    area.moveLeft(nil)
    area.moveLeft(nil)
    expect(caret(pill.location), "left over a pill")
    area.moveRightAndModifySelection(nil)
    expect(pill, "a selection to the right")
    area.moveLeftAndModifySelection(nil)
    expect(caret(pill.location), "a selection taken back")
    area.setSelectedRange(caret(NSMaxRange(pill)))
    area.moveLeftAndModifySelection(nil)
    expect(pill, "a selection to the left")
    area.setSelectedRange(caret(pill.location + 5))
    expect(caret(NSMaxRange(pill)), "a caret in a pill")
    area.setSelectedRange(NSRange(location: 2, length: 6))
    expect(NSRange(2..<NSMaxRange(pill)), "a selection of half a pill")

    // Backspace selects a pill and then deletes it. Undo brings it back whole.
    let short = source.replacingOccurrences(of: sam, with: "")
    area.setSelectedRange(caret(NSMaxRange(pill)))
    area.deleteBackward(nil)
    expect(pill, "Backspace")
    check(area.string == source, "Backspace deleted a pill at once")
    area.deleteBackward(nil)
    check(area.string == short, "deleted \(area.string)")
    until("the deletion") { value() == short }
    area.undo(nil)
    check(area.string == source && labels() == ["Sam Lee", "Kim"], "undone \(area.string)")
    until("the undone value") { value() == source }
    area.setSelectedRange(caret(pill.location))
    area.deleteForward(nil)
    expect(pill, "Delete")
    area.setSelectedRange(caret(NSMaxRange(pill)))
    area.deleteWordBackward(nil)
    check(!area.string.contains("who:1"), "a part of a pill is left in \(area.string)")
    area.undo(nil)
    check(area.string == source && labels().count == 2, "undone \(area.string)")

    // Text beside a pill is not a part of it, whether it is typed or composed.
    area.setSelectedRange(caret(NSMaxRange(pill)))
    area.insertText("!", replacementRange: area.selectedRange())
    check(area.string.contains("\(sam)! now") && labels().count == 2, "typed \(area.string)")
    let none = NSRange(location: NSNotFound, length: 0)
    for before in [false, true] {
      pill = at(sam)
      area.setSelectedRange(caret(before ? pill.location : NSMaxRange(pill)))
      area.setMarkedText(
        "か", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
      check(area.hasMarkedText() && labels().count == 2, "a composition hides \(labels())")
      let spoken = area.accessibilityValue() ?? ""
      check(spoken.contains("か") && spoken.contains("Sam from work"), "speech \(spoken)")
      area.insertText("蚊", replacementRange: none)
      check(area.string.contains(before ? "蚊\(sam)" : "\(sam)蚊"), "composed \(area.string)")
      check(!area.hasMarkedText() && labels().count == 2, "composed \(labels())")
    }

    // A plain destination, another editor and speech each get different words.
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    area.setSelectedRange(at(sam))
    board.clearContents()
    check(area.writeSelection(to: board, types: area.writablePasteboardTypes), "nothing was copied")
    check(
      board.string(forType: .string) == "Sam Lee", "copied \(board.string(forType: .string) ?? "")")
    let token = NSPasteboard.PasteboardType("dev.exact.atom-source")
    check(board.string(forType: token) == sam, "missing source")
    let html = board.string(forType: .html) ?? ""
    check(html.contains("Sam Lee") && !html.contains("who:1"), "copied HTML \(html)")
    check(board.string(forType: MacMarkdownPaste.markdown) == sam, "missing Markdown")
    let spoken = area.accessibilityValue() ?? ""
    check(spoken.contains("蚊Sam from work蚊! now") && spoken.contains("by Kim"), spoken)
    let part = area.accessibilityString(for: NSRange(location: at(sam).location + 1, length: 2))
    check(part == "", "a part of a pill is \(part ?? "nothing")")

    board.clearContents()
    plain.setSelectedRange(ann)
    check(plain.writeSelection(to: board, types: plain.writablePasteboardTypes), "no mention")
    check(
      board.string(forType: .string) == "Ann Lee" && board.string(forType: token) == "@ann",
      "plain copy \(board.string(forType: .string) ?? "")")
    func checkPlainFormats() {
      for type in [NSPasteboard.PasteboardType.rtf, .rtfd] {
        check(board.data(forType: type) == nil, "unexpected \(type.rawValue)")
      }
    }
    checkPlainFormats()
    let prior = area.string
    until("the composed value") { value() == prior }
    _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
    area.setSelectedRange(at("Ask"))
    check(area.readSelection(from: board), "paste refused")
    check(
      area.string == prior.replacingOccurrences(of: "Ask", with: "@ann")
        && labels() == ["Ann Lee", "Sam Lee", "Kim"], "paste \(area.string)")
    area.undo(nil)
    check(area.string == prior && labels() == ["Sam Lee", "Kim"], "paste undo \(area.string)")

    area.setSelectedRanges(
      [at(sam), at(kim)].map { NSValue(range: $0) }, affinity: .downstream, stillSelecting: false)
    board.clearContents()
    check(area.writeSelection(to: board, types: area.writablePasteboardTypes), "no ranges")
    check(
      board.string(forType: .string) == "Sam LeeKim" && board.string(forType: token) == sam + kim,
      "several pills \(board.types ?? [])")
    checkPlainFormats()

    // The picture arrives in the pill. A new face draws again in the same field.
    func vivid() -> Bool {
      let bitmap = area.bitmapImageRepForCachingDisplay(in: area.bounds)!
      area.cacheDisplay(in: area.bounds, to: bitmap)
      var count = 0
      for x in 0..<bitmap.pixelsWide {
        for y in 0..<min(60, bitmap.pixelsHigh) {
          guard let c = bitmap.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
          let parts = [c.redComponent, c.greenComponent, c.blueComponent]
          if c.alphaComponent > 0.9, parts.max()! - parts.min()! > 0.25 { count += 1 }
        }
      }
      return count > 20
    }
    until("the picture", vivid)
    let held = caret(NSMaxRange(at(sam)) + 3)
    area.setSelectedRange(held)
    check(host.performAccessiblePress(find("rename")!), "no press")
    until("the new label") { labels() == ["Samantha Lee", "Kim"] }
    expect(held, "the caret after a new face")
    check(
      (host.views[find("field")!] as? SceneTextAreaScroll)?.textArea === area,
      "a new face mounted another field")
    // Two equal pills are two, and the app's own value has them at once.
    check(host.performAccessiblePress(find("reset")!), "no press")
    until("the app's value") { labels() == ["Samantha Lee", "Samantha Lee"] }
    check(
      plain.string == "@ann and @ann, _all_" && labels(plain) == ["Ann Lee", "Ann Lee"],
      plain.string)
    area.setSelectedRange(caret(area.string.utf16.count))
    area.deleteBackward(nil)
    expect(NSRange(location: 17, length: 12), "the second of two pills")

    // A source without a label takes the font and the ink around it. A face that arrives for the
    // text around the caret moves the caret to the pill's end.
    check(host.performAccessiblePress(find("mention")!), "no press")
    until("the unnamed link") { labels() == ["Cy"] }
    area.setSelectedRange(caret(area.string.utf16.count))
    until("the hidden syntax") {
      let hidden = area.textStorage!.attribute(.font, at: at("[]").location, effectiveRange: nil)
      return (hidden as? NSFont).map { $0.pointSize < 1 } == true
    }
    let cy = pills()[0].1
    check(cy.font.pointSize == area.authoredStyle!.font.pointSize, "drawn at \(cy.font.pointSize)")
    area.setSelectedRange(caret(at("@sam").location + 2))
    check(host.performAccessiblePress(find("join")!), "no press")
    until("the new pill") { labels() == ["Samuel", "Cy"] }
    let (first, last) = (at("@sam"), at("[](who:3)"))
    expect(caret(NSMaxRange(first)), "a caret in a new pill")

    // Each of two selections takes all of its pill, and they are deleted together.
    area.setSelectedRanges(
      [first, last].map { NSValue(range: NSRange(location: $0.location + 1, length: 2)) },
      affinity: .downstream, stillSelecting: false)
    check(area.selectedRanges.map(\.rangeValue) == [first, last], "\(area.selectedRanges)")
    area.deleteBackward(nil)
    check(area.string == "With  and \n\nLast", "left \(area.string)")

    // A source across two paragraphs stays as it is.
    area.selectAll(nil)
    area.insertText("[Sam\u{2029}Lee](who:1) x ", replacementRange: area.selectedRange())
    window.displayIfNeeded()
    check(labels().isEmpty, "a pill in two paragraphs: \(labels())")

    // A composition that is kept as it stands can become a pill.
    area.setMarkedText(
      "@sam ", selectedRange: NSRange(location: 5, length: 0), replacementRange: none)
    check(labels().isEmpty, "a pill in a composition: \(labels())")
    area.unmarkText()
    check(labels() == ["Samuel"], "a kept composition: \(labels())")
    area.selectAll(nil)
    area.insertText("**[](who:3)** and [Mail](mailto:help)", replacementRange: area.selectedRange())
    area.selectAll(nil)
    board.clearContents()
    check(area.writeSelection(to: board, types: area.writablePasteboardTypes), "no HTML")
    let rich = board.string(forType: .html) ?? ""
    check(
      rich.contains("<strong>Cy</strong>") && rich.contains("Mail") && !rich.contains("href"), rich)

    check(window.makeFirstResponder(plain), "plain focus")
    let old = plain.string
    plain.selectedRanges = [NSRange(5..<8), NSRange(15..<20)].map { NSValue(range: $0) }
    board.clearContents()
    board.setString("@ann", forType: token)
    board.setString("Ann Lee", forType: .string)
    check(plain.readSelection(from: board), "multi-range paste refused")
    check(plain.string == "@ann @ann @ann, ", "multi-range paste \(plain.string)")
    check(plain.selectedRange() == caret(9), "paste caret \(plain.selectedRange())")
    plain.undo(nil)
    check(plain.string == old, "multi-range paste undo \(plain.string)")
    if !failures.isEmpty { fatalError(failures.joined(separator: "\n")) }
  }
}
