import UIKit

/// Drives a text's pills through a new label, a wrapped line, a loaded picture and a copy.
@MainActor final class AtomChecks {
  private weak var host: SessionView?
  private var failures: [String] = []
  private var attempts = 0
  private var before: [String: UIView] = [:]
  private var unchanged: NSAttributedString?

  init(_ host: SessionView) {
    self.host = host
    host.overrideUserInterfaceStyle = .light
    later { self.open() }
  }

  private func view(_ name: String) -> UIView? {
    host?.views.values.first { $0.accessibilityIdentifier == name }
  }

  private func label(_ name: String) -> UILabel { view(name) as? UILabel ?? UILabel() }

  private func pills(_ text: NSAttributedString?) -> [AtomPill] {
    guard let text else { return [] }
    return (0..<text.length).compactMap {
      text.attribute(.attachment, at: $0, effectiveRange: nil) as? AtomPill
    }
  }

  private func check(_ holds: Bool, _ claim: String) {
    if !holds { failures.append(claim) }
  }

  /// The pixels of an image that hold a colour, as red, green, blue and alpha.
  private func pixels(_ image: UIImage?, _ holds: (Int, Int, Int, Int) -> Bool) -> [(
    x: Int, y: Int
  )] {
    guard let image = image?.cgImage else { return [] }
    let (width, height) = (image.width, image.height)
    var bytes = [UInt8](repeating: 0, count: width * height * 4)
    bytes.withUnsafeMutableBytes {
      CGContext(
        data: $0.baseAddress, width: width, height: height, bitsPerComponent: 8,
        bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)?
        .draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    }
    let channels = bytes.map(Int.init)
    return stride(from: 0, to: channels.count, by: 4).compactMap { at in
      holds(channels[at], channels[at + 1], channels[at + 2], channels[at + 3])
        ? (at / 4 % width, at / 4 / width) : nil
    }
  }

  private func columns(_ image: UIImage?, _ holds: (Int, Int, Int, Int) -> Bool) -> [Int] {
    pixels(image, holds).map(\.x)
  }

  private func drawing(_ view: UIView) -> UIImage {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    return UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { _ in
      view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
    }
  }

  /// One pill alone, a pixel for each point, in a line of this width.
  private func drawing(_ name: String, in line: CGFloat = 0) -> UIImage? {
    guard let pill = pills(label(name).attributedText).first else { return nil }
    let box = pill.attachmentBounds(
      for: nil, proposedLineFragment: CGRect(x: 0, y: 0, width: line, height: 0),
      glyphPosition: .zero, characterIndex: 0)
    let image = pill.image(forBounds: box, textContainer: nil, characterIndex: 0)
    return image.map { whole in
      let format = UIGraphicsImageRendererFormat()
      format.scale = 1
      return UIGraphicsImageRenderer(size: box.size, format: format).image { _ in
        whole.draw(in: CGRect(origin: .zero, size: box.size))
      }
    }
  }

  /// The card is vivid. The ink, the fill and the border are not.
  private let vivid = { (r: Int, g: Int, b: Int, _: Int) in max(r, g, b) - min(r, g, b) > 60 }

  private func pictured(_ view: UIView) -> Bool { columns(drawing(view), vivid).count > 20 }

  /// `#112233`, the name's ink in the light appearance.
  private func lightInk(_ view: UIView) -> Bool {
    columns(drawing(view)) { r, _, b, a in a > 250 && b < 70 && b - r > 25 }.count > 5
  }

  /// A picture at hand is in its pill's first drawing, which edits no text.
  private func checkCached() {
    guard let host, let text = view("copied") as? UITextView,
      let pill = pills(text.attributedText).first
    else { return check(false, "no selectable pill") }
    let fresh = AtomPill(pill.label, pill.font, pill.room, pill.paint, in: host, text)
    var edits = 0
    let watch = NotificationCenter.default.addObserver(
      forName: NSTextStorage.didProcessEditingNotification, object: text.textStorage, queue: nil
    ) { _ in edits += 1 }
    let box = CGRect(x: 0, y: 0, width: 80, height: 16)
    let image = fresh.image(forBounds: box, textContainer: nil, characterIndex: 0)
    NotificationCenter.default.removeObserver(watch)
    check(columns(image, vivid).count > 20, "a cached picture is not drawn at once")
    check(edits == 0, "a cached picture edits its text")
  }

  private func copied(_ select: () -> UIResponder?) -> String? {
    UIPasteboard.general.string = nil
    let responder = select()
    responder?.selectAll(nil)
    responder?.copy(nil)
    return UIPasteboard.general.string
  }

  private func open() {
    attempts += 1
    guard let host, host.acknowledgement == nil, view("promote") != nil,
      pictured(label("by")) || attempts == 80
    else { return later { self.open() } }
    let food = label("food")
    check(food.attributedText?.string == "Food \u{FFFC}", "the pill is not one item")
    check(pills(food.attributedText).first?.label == "1", "the first label is not drawn")
    check(food.accessibilityLabel == "Food Rank one", "speech \(food.accessibilityLabel ?? "")")
    check(label("by").accessibilityLabel == "By Sam Lee, today", "speech without a name")
    check(pills(label("kim").attributedText).first?.label == "Kim", "a pill needs no face")
    for name in ["food", "by", "narrow", "kim"] {
      let text = label(name)
      let fit = text.sizeThatFits(
        CGSize(width: text.bounds.width, height: .greatestFiniteMagnitude))
      check(abs(fit.height - text.bounds.height) < 1, "\(name) draws \(fit) in \(text.bounds)")
    }
    check(label("narrow").bounds.height > label("by").bounds.height * 1.5, "no second line")
    check(abs(label("by").bounds.height - label("kim").bounds.height) < 0.5, "a taller line")
    // Foundation can share equal attributes. A picture then repaints only one of their texts.
    let first = pills(label("by").attributedText).first
    check(first != nil && first !== pills(label("narrow").attributedText).first, "a shared pill")
    for name in ["by", "narrow", "copied"] {
      check(view(name).map(pictured) == true, "\(name) has no picture")
      check(view(name).map(lightInk) == true, "\(name) has another ink")
    }
    // The symbol comes first, in the text's ink. The label follows it.
    let symbol = columns(drawing("food")) { _, _, _, a in a > 128 }
    check(symbol.contains { $0 < 12 } && symbol.contains { $0 > 16 }, "no symbol")
    // A pill's icon stands where its line starts.
    let sides = ["by", "rtl", "arabic", "mixed"].map { name -> Double in
      let image = drawing(name)
      let found = columns(image, vivid)
      return Double(found.reduce(0, +)) / Double(max(1, found.count)) / (image?.size.width ?? 1)
    }
    check(
      sides[0] > 0 && sides[0] < 0.4 && sides[1...].allSatisfy { $0 > 0.6 }, "icons at \(sides)")
    let green = columns(drawing("filled")) { r, g, b, a in r < 40 && g > 120 && b < 40 && a > 250 }
    check(green.count > 100, "a face's fill is not drawn")
    check(label("huge").bounds.width <= 80.5, "a huge icon widens its line")
    checkNote()
    checkCached()
    let paints = ["caf\u{E9}", "cafe\u{301}"].map { AtomPaint([3, "", $0, 0, -1, 0, 0, 0, 0, 0]) }
    check(paints[0] != paints[1], "two spellings of a source are one")

    let text = view("copied") as? UITextView
    check(text?.accessibilityLabel == "By Sam Lee, today", "speech of a selectable text")
    var source = copied { text }
    check(source == "By [Sam](who:1), today", "copied \(source ?? "nothing")")
    let rich = view("rich")
    source = copied { rich }
    check(source == "Plain bold", "copied \(source ?? "nothing")")
    let twice = view("twice")
    source = copied { twice }
    check(source == "[1](rank:key)[1](rank:key)", "copied \(source ?? "nothing")")
    let red = twice.map { columns(drawing($0)) { r, g, b, _ in r > 120 && g < 60 && b < 60 } }
    check((red?.count ?? 0) > 5, "a pill without the text's ink")
    let group = view("group")?.subviews.first { $0 is UITextInput }
    source = copied {
      let reader = group as? UITextInteractionDelegate
      _ = reader?.interactionShouldBegin?(
        UITextInteraction(for: .nonEditable), at: CGPoint(x: 8, y: 8))
      return group
    }
    check(source == "Food [1](rank:key)\n\nTea", "copied \(source ?? "nothing")")
    (before["food"], unchanged) = (food, label("by").attributedText)
    before["width"] = UIView(frame: food.bounds)
    host.press(view("promote") as! UIControl)
    attempts = 0
    later { self.promoted() }
  }

  /// A pill with square corners and an underline, shortened to its line.
  private func checkNote() {
    let image = drawing("long", in: 80)
    let height = Int(image?.size.height ?? 0)
    check(image?.size.width == 80 && label("long").bounds.width <= 80.5, "a pill past its line")
    let corner = columns(image) { _, _, _, a in a > 250 }.filter { $0 == 0 }
    check(corner.count >= height - 2, "\(corner.count) of \(height) rows start at the edge")
    let ink = pixels(image) { r, g, _, _ in g - r > 60 }
    let line = Set(ink.map(\.x))
    check((20..<50).allSatisfy(line.contains), "no underline")
    let tops = ink.filter { $0.y < height / 2 }.map(\.x)
    check(tops.contains { $0 < 40 } && !tops.contains { $0 >= 60 }, "a label cut without a sign")
  }

  private func promoted() {
    attempts += 1
    let food = label("food")
    guard let host, host.acknowledgement == nil,
      pills(food.attributedText).first?.label == "12" || attempts == 80
    else { return later { self.promoted() } }
    check(food === before["food"], "a new label mounted another view")
    check(pills(food.attributedText).first?.label == "12", "the label did not change")
    check(food.accessibilityLabel == "Food Rank twelve", "the name did not change")
    check(food.bounds.width > before["width"]!.bounds.width + 4, "the text kept its width")
    check(label("by").attributedText === unchanged, "an unchanged text was drawn again")
    host.overrideUserInterfaceStyle = .dark
    later {
      for name in ["by", "copied"] {
        let view = self.view(name) ?? UIView()
        self.check(self.pictured(view), "\(name) loses its picture in the dark")
        self.check(!self.lightInk(view), "\(name) keeps its light ink in the dark")
      }
      self.finish()
    }
  }

  private func later(_ next: @escaping () -> Void) {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05, execute: next)
  }

  private func finish() {
    let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("atoms.json")
    try! JSONSerialization.data(withJSONObject: ["failures": failures]).write(
      to: path, options: .atomic)
  }
}
