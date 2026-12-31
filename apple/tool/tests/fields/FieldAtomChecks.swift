import UIKit

private final class PillDrag: NSObject, UITextDragRequest {
  let dragRange: UITextRange
  init(_ range: UITextRange) { dragRange = range }
  let isSelected = true
  let suggestedItems: [UIDragItem] = []
  let existingItems: [UIDragItem] = []
  var dragSession: any UIDragSession { fatalError("no live drag") }
}

/// Moves a caret, deletes, undoes and composes around the pills of a field.
@MainActor final class FieldAtomChecks {
  private weak var host: SessionView?
  private var failures: [String] = []
  private let (sam, kim) = ("[Sam](who:1)", "[Kim](who:2)")
  private var source = ""

  init(_ host: SessionView) {
    self.host = host
    host.overrideUserInterfaceStyle = .light
    wait({ self.labels().count == 2 }) { self.transfers() }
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

  private func transfers() {
    guard let reader = view("reader") as? UITextView else {
      check(false, "no reader")
      return typePlain()
    }
    reader.selectAll(nil)
    plain.selectedRange = NSRange(6..<10)
    drag(reader, "By Sam Lee", "By \(sam)") {
      self.drag(self.plain, "Ann Lee", "@ann") { self.typePlain() }
    }
  }

  private func drag(
    _ view: UITextView, _ label: String, _ source: String, _ next: @escaping () -> Void
  ) {
    guard let range = view.selectedTextRange,
      let items = view.textDragDelegate?.textDraggableView?(view, itemsForDrag: PillDrag(range)),
      items.count == 1, let provider = items.first?.itemProvider
    else {
      check(false, "no drag for \(source)")
      return next()
    }
    Task {
      let plain = await withCheckedContinuation { done in
        provider.loadObject(ofClass: NSString.self) { text, _ in
          done.resume(returning: text as? String)
        }
      }
      let token = await withCheckedContinuation { done in
        provider.loadDataRepresentation(forTypeIdentifier: "dev.exact.atom-source") { data, _ in
          done.resume(returning: data)
        }
      }
      check(plain == label && token == Data(source.utf8), "drag \(source)")
      next()
    }
  }

  /// A plain field draws its tokens, and every other character is text.
  private func typePlain() {
    let plain = plain
    let literal = plain.text ?? ""
    check(labels(plain) == ["Ann Lee", "Ann Lee"], "plain pills \(labels(plain))")
    check(plain.becomeFirstResponder(), "no focus in the plain field")
    plain.selectedRange = caret(literal.utf16.count)
    plain.insertText(" ")
    check(labels(plain) == ["Ann Lee", "Ann Lee"], "after a space \(labels(plain))")
    // UIKit undoes the edits of one event together.
    wait({ true }) { self.pasteInsidePill(plain, literal) }
  }

  private func pasteInsidePill(_ plain: UITextView, _ literal: String) {
    for (target, replacement) in [(NSRange(7..<9), "new"), (caret(8), "@annnew")] {
      guard let field = plain as? TextInputView, let part = field.textInputRange(target),
        let delegate = plain.pasteDelegate
      else {
        check(false, "no paste delegate")
        break
      }
      let result = delegate.textPasteConfigurationSupporting?(
        plain, performPasteOf: NSAttributedString(string: "new"), to: part)
      check(
        plain.text == "*Ask* \(replacement) # [Sam](who:1) @ann "
          && result.flatMap { plain.text(in: $0) } == "new",
        "paste at \(target) left \(plain.text!)")
      plain.undoManager?.undo()
      check(plain.text == literal + " ", "partial undo \(plain.text!)")
    }
    wait({ true }) {
      self.deletePlain(plain, "\(literal) ")
      self.pasteMention()
    }
  }

  private func deletePlain(_ plain: UITextView, _ source: String) {
    let ann = NSRange(location: 6, length: 4)
    plain.selectedRange = caret(NSMaxRange(ann))
    plain.deleteBackward()
    check(plain.selectedRange == ann, "Backspace selects \(plain.selectedRange)")
    plain.cut(nil)
    check(UIPasteboard.general.string == "Ann Lee", "cut \(UIPasteboard.general.string ?? "")")
    let left = plain.text.replacingOccurrences(of: "  ", with: " ")
    check(left == "*Ask* # [Sam](who:1) @ann ", "plain cut \(left)")
    plain.undoManager?.undo()
    check(plain.text == source && labels(plain).count == 2, "plain undo \(plain.text!)")
    let said = plain.accessibilityValue ?? ""
    check(said.hasPrefix("*Ask* Ann from home # [Sam](who:1)"), "plain speech \(said)")
  }

  private func pasteMention() {
    let area = area
    let draft = area.text!
    check(area.becomeFirstResponder(), "no focus for paste")
    area.selectedRange = at("Ask")
    area.paste(nil)
    wait({ area.text != draft }) {
      self.check(
        area.text == draft.replacingOccurrences(of: "Ask", with: "@ann")
          && self.labels().first == "Ann Lee", "mention paste \(area.text!)")
      area.undoManager?.undo()
      self.check(area.text == draft, "mention undo \(area.text!)")
      self.wait({ self.value == draft }) { self.open() }
    }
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
    let token = UIPasteboard.general.data(forPasteboardType: "dev.exact.atom-source")
    check(copied == "Sam Lee" && token == Data(sam.utf8), "copied \(copied)")
    let spoken = area.accessibilityValue ?? ""
    check(spoken.contains("蚊Sam from work蚊! now") && spoken.contains("by Kim"), "speech \(spoken)")
    let original = area.text!
    area.selectedRange = at(kim)
    area.paste(nil)
    wait({ area.text != original }) {
      self.check(
        area.text == original.replacingOccurrences(of: self.kim, with: self.sam),
        "paste \(area.text!)")
      area.undoManager?.undo()
      self.check(area.text == original, "paste undo \(area.text!)")
      self.afterPaste(area)
    }
  }

  private func afterPaste(_ area: UITextView) {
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
        plain.text == "@ann and @ann, _all_" && self.labels(plain) == ["Ann Lee", "Ann Lee"],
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
      self.recyclePlain()
      self.finish()
    }
  }

  private func recyclePlain() {
    guard let host, let other = view("empty") as? UITextView else {
      return check(false, "no empty field")
    }
    let reused = plain
    let id = UInt32(other.tag)
    let old = UInt32(reused.tag)
    defer {
      reused.tag = Int(old)
      host.views[old] = reused
      host.views[id] = other
    }
    check(reused.pasteDelegate === host && other.pasteDelegate == nil, "initial delegates")
    host.views[old] = nil
    host.resetRecycledInput(old, reused)
    host.views[id] = reused
    reused.tag = Int(id)
    host.controlFace(id)
    check(reused.pasteDelegate == nil && reused.textDragDelegate == nil, "stale paste delegate")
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
