import UIKit

/// Moves a caret, deletes, undoes and composes around the pills of a field.
@MainActor final class FieldAtomChecks {
  private weak var host: SessionView?
  private var failures: [String] = []
  private let (sam, kim) = ("[Sam](who:1)", "[Kim](who:2)")
  private var source = ""

  init(_ host: SessionView) {
    self.host = host
    host.overrideUserInterfaceStyle = .light
    wait({ self.labels().count == 2 }) { self.typePlain() }
  }

  private func view(_ name: String) -> UIView? {
    host?.views.values.first { $0.accessibilityIdentifier == name }
  }

  private var area: UITextView { view("field") as? UITextView ?? UITextView() }
  private var plain: UITextView { view("plain") as? UITextView ?? UITextView() }
  private var value: String { (view("value") as? UILabel)?.text ?? "" }

  private func check(_ holds: Bool, _ claim: String) {
    if !holds { failures.append(claim) }
  }

  private func expect(_ range: NSRange, _ claim: String) {
    check(area.selectedRange == range, "\(claim): \(area.selectedRange), not \(range)")
  }

  private func at(_ text: String) -> NSRange { (area.text as NSString).range(of: text) }
  private func caret(_ offset: Int) -> NSRange { NSRange(location: offset, length: 0) }

  /// The pills TextKit has laid out, by the place of the first character of their source.
  private func pills(_ field: UITextView? = nil) -> [(Int, AtomPill)] {
    guard let content = (field ?? area).textLayoutManager?.textContentManager else { return [] }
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

  private func labels(_ field: UITextView? = nil) -> [String] { pills(field).map(\.1.label) }

  private func edge(_ offset: Int) -> CGFloat {
    area.position(from: area.beginningOfDocument, offset: offset)
      .map { area.caretRect(for: $0).minX } ?? 0
  }

  /// Moves an end of the selection as an arrow key does: by one position of TextKit's.
  private func arrow(_ direction: UITextLayoutDirection, extend: Bool = false) {
    guard let range = area.selectedTextRange else { return }
    let back = direction == .left
    let from = back ? range.start : range.end
    guard let next = area.position(from: from, in: direction, offset: 1) else { return }
    area.selectedTextRange =
      extend
      ? area.textRange(from: back ? next : range.start, to: back ? range.end : next)
      : area.textRange(from: next, to: next)
  }

  /// The card is vivid. The ink, the fill and the border are not.
  private func pictured() -> Bool {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    let image = UIGraphicsImageRenderer(bounds: area.bounds, format: format).image { _ in
      area.drawHierarchy(in: area.bounds, afterScreenUpdates: true)
    }
    guard let image = image.cgImage else { return false }
    let (width, height) = (image.width, min(30, image.height))
    var bytes = [UInt8](repeating: 0, count: width * image.height * 4)
    bytes.withUnsafeMutableBytes {
      CGContext(
        data: $0.baseAddress, width: width, height: image.height, bitsPerComponent: 8,
        bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)?
        .draw(image, in: CGRect(x: 0, y: 0, width: width, height: image.height))
    }
    return stride(from: 0, to: width * height * 4, by: 4).filter {
      let parts = bytes[$0..<$0 + 3]
      return parts.max()! - parts.min()! > 60
    }.count > 20
  }

  /// A plain field draws its tokens, and every other character is text.
  private func typePlain() {
    let plain = plain
    let literal = plain.text ?? ""
    check(labels(plain) == ["Ann Lee"], "plain pills \(labels(plain))")
    check(plain.becomeFirstResponder(), "no focus in the plain field")
    plain.selectedRange = caret(literal.utf16.count)
    plain.insertText(" ")
    check(labels(plain) == ["Ann Lee", "Ann Lee"], "a typed token \(labels(plain))")
    // UIKit undoes the edits of one event together.
    wait({ true }) {
      self.deletePlain(plain, "\(literal) ")
      self.open()
    }
  }

  private func deletePlain(_ plain: UITextView, _ source: String) {
    let ann = NSRange(location: 6, length: 4)
    plain.selectedRange = caret(NSMaxRange(ann))
    plain.deleteBackward()
    check(plain.selectedRange == ann, "Backspace selects \(plain.selectedRange)")
    plain.deleteBackward()
    let left = plain.text.replacingOccurrences(of: "  ", with: " ")
    check(left == "*Ask* # [Sam](who:1) @ann ", "plain deletion \(left)")
    plain.undoManager?.undo()
    check(plain.text == source && labels(plain).count == 2, "plain undo \(plain.text!)")
    let said = plain.accessibilityValue ?? ""
    check(said.hasPrefix("*Ask* Ann from home # [Sam](who:1)"), "plain speech \(said)")
  }

  private func open() {
    let area = area
    source = area.text
    check(labels() == ["Sam Lee", "Kim"], "pills \(labels())")
    check(area.becomeFirstResponder(), "no focus")
    var pill = at(sam)
    check(pills().map(\.0) == [pill.location, at(kim).location], "places \(pills().map(\.0))")
    let width = edge(NSMaxRange(pill)) - edge(pill.location)
    check(abs(width - pills()[0].1.width) < 1, "\(width) wide, not \(pills()[0].1.width)")
    check(value == source, "the value is not the source")

    area.selectedRange = caret(pill.location)
    arrow(.right)
    expect(caret(NSMaxRange(pill)), "right over a pill")
    arrow(.right)
    expect(caret(NSMaxRange(pill) + 1), "right from a pill")
    arrow(.left)
    arrow(.left)
    expect(caret(pill.location), "left over a pill")
    arrow(.right, extend: true)
    expect(pill, "a selection to the right")
    area.selectedRange = caret(NSMaxRange(pill))
    arrow(.left, extend: true)
    expect(pill, "a selection to the left")
    area.selectedRange = caret(pill.location + 5)
    expect(caret(NSMaxRange(pill)), "a caret in a pill")
    area.selectedRange = NSRange(location: 2, length: 6)
    expect(NSRange(2..<NSMaxRange(pill)), "a selection of half a pill")

    area.selectedRange = caret(NSMaxRange(pill))
    area.deleteBackward()
    expect(pill, "Backspace")
    check(area.text == source, "Backspace deleted a pill at once")
    area.deleteBackward()
    // UIKit's smart deletion can take one of the two spaces around a word.
    let left = area.text.replacingOccurrences(of: "  ", with: " ")
    check(left == source.replacingOccurrences(of: "\(sam) ", with: ""), "deleted \(area.text!)")
    area.undoManager?.undo()
    check(area.text == source && labels() == ["Sam Lee", "Kim"], "undone \(area.text!)")

    // UIKit asks for a word's part of the source, and the whole pill goes.
    let part = NSRange(location: NSMaxRange(pill) - 2, length: 2)
    let allowed = area.delegate?.textView?(area, shouldChangeTextIn: part, replacementText: "")
    check(allowed == false && !area.text.contains("who:1"), "a part is left in \(area.text!)")
    area.undoManager?.undo()
    check(area.text == source && labels().count == 2, "undone \(area.text!)")

    area.selectedRange = caret(NSMaxRange(pill))
    area.insertText("!")
    check(area.text.contains("\(sam)! now") && labels().count == 2, "typed \(area.text!)")
    for before in [false, true] {
      pill = at(sam)
      area.selectedRange = caret(before ? pill.location : NSMaxRange(pill))
      area.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0))
      check(area.markedTextRange != nil, "no composition")
      check(labels().count == 2, "a composition hides \(labels())")
      let spoken = area.accessibilityValue ?? ""
      check(spoken.contains("か") && spoken.contains("Sam from work"), "speech \(spoken)")
      area.insertText("蚊")
      check(area.text.contains(before ? "蚊\(sam)" : "\(sam)蚊"), "composed \(area.text!)")
      check(area.markedTextRange == nil && labels().count == 2, "composed \(labels())")
    }

    UIPasteboard.general.string = nil
    area.selectedRange = at(sam)
    area.copy(nil)
    let copied = UIPasteboard.general.string ?? "nothing"
    check(copied == sam, "copied \(copied)")
    let spoken = area.accessibilityValue ?? ""
    check(spoken.contains("蚊Sam from work蚊! now") && spoken.contains("by Kim"), "speech \(spoken)")
    wait({ self.pictured() && self.value == area.text }) {
      self.check(self.pictured(), "no picture")
      self.check(self.value == area.text, "the value is \(self.value)")
      let held = self.caret(20)
      area.selectedRange = held
      self.press("rename")
      self.wait({ self.labels() == ["Samantha Lee", "Kim"] }) {
        self.expect(held, "the caret after a new face")
        self.renamed(area)
      }
    }
  }

  private func renamed(_ before: UITextView) {
    check(labels() == ["Samantha Lee", "Kim"], "renamed \(labels())")
    check(area === before, "a new face mounted another field")
    press("reset")
    wait({ self.labels() == ["Samantha Lee", "Samantha Lee"] }) {
      self.check(self.labels() == ["Samantha Lee", "Samantha Lee"], "reset \(self.labels())")
      let plain = self.plain
      self.check(
        plain.text == "@ann and @ann, _all_" && self.labels(plain) == ["Ann Lee"],
        "plain reset \(plain.text!)")
      self.area.selectedRange = self.caret(self.area.text.utf16.count)
      self.area.deleteBackward()
      self.expect(NSRange(location: 17, length: 12), "the second of two pills")
      // A text that is too long for the field takes the pill's whole place and is cut to fit.
      let part = NSRange(location: 20, length: 2)
      let long = String(repeating: "x", count: 300)
      let added = self.area.delegate?.textView?(
        self.area, shouldChangeTextIn: part, replacementText: long)
      let cut = "One \(self.sam) " + String(repeating: "x", count: 183)
      self.check(added == false && self.area.text == cut, "too long: \(self.area.text!)")
      self.press("mention")
      self.wait({ self.labels() == ["Cy"] }) { self.mentioned() }
    }
  }

  /// A face that arrives for the text around the caret moves the caret to the pill's end.
  private func mentioned() {
    check(labels() == ["Cy"], "mentioned \(labels())")
    area.selectedRange = caret(at("@sam").location + 2)
    press("join")
    wait({ self.labels() == ["Samuel", "Cy"] }) {
      self.check(self.labels() == ["Samuel", "Cy"], "joined \(self.labels())")
      self.expect(self.caret(NSMaxRange(self.at("@sam"))), "a caret in a new pill")
      // A source across two paragraphs stays as it is.
      self.area.selectAll(nil)
      self.area.insertText("[Sam\u{2029}Lee](who:1) x ")
      self.area.layoutIfNeeded()
      self.check(self.labels().isEmpty, "a pill in two paragraphs: \(self.labels())")
      // A composition that is kept as it stands can become a pill.
      self.area.setMarkedText("@sam ", selectedRange: NSRange(location: 5, length: 0))
      self.check(self.labels().isEmpty, "a pill in a composition: \(self.labels())")
      self.area.unmarkText()
      self.check(self.labels() == ["Samuel"], "a kept composition: \(self.labels())")
      self.finish()
    }
  }

  private func press(_ name: String) {
    guard let button = view(name) as? UIControl else { return check(false, "no \(name)") }
    host?.press(button)
  }

  private func wait(
    _ ready: @escaping () -> Bool, _ attempts: Int = 80, _ next: @escaping () -> Void
  ) {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
      if attempts == 0 || self.host?.acknowledgement == nil && ready() { return next() }
      self.wait(ready, attempts - 1, next)
    }
  }

  private func finish() {
    let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("field-atoms.json")
    try! JSONSerialization.data(withJSONObject: ["failures": failures]).write(
      to: path, options: .atomic)
  }
}
