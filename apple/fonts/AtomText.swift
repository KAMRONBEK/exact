import UIKit

extension AtomPill {
  /// The pill's picture. `ink` is the colour of the text around it.
  func image(_ size: CGSize, _ ink: UIColor?) -> UIImage? {
    // Measurement asks for the bounds alone.
    guard let host, let view, size.width > 0, size.height > 0 else { return UIImage() }
    let ink = ink ?? (view as? UILabel)?.textColor ?? .label
    let format = UIGraphicsImageRendererFormat(for: view.traitCollection)
    return UIGraphicsImageRenderer(size: size, format: format).image { renderer in
      view.traitCollection.performAsCurrent {
        draw(
          CGRect(origin: .zero, size: size), in: renderer.cgContext, host, ink,
          dark: UITraitCollection.current.userInterfaceStyle == .dark, format.scale)
      }
    }
  }
}

func atomColour(_ rgba: UInt32) -> UIColor {
  let part = { (shift: UInt32) in CGFloat(rgba >> shift & 255) / 255 }
  return UIColor(red: part(24), green: part(16), blue: part(8), alpha: part(0))
}

extension UIImage {
  func paint(_ frame: CGRect) { draw(in: frame) }
}

extension SessionView {
  /// A symbol in the pill's ink.
  func atomSymbol(_ name: String, _ side: CGFloat, _ font: UIFont, _ ink: UIColor) -> UIImage? {
    // An app's own icon is a picture without a symbol's weights.
    let symbol = symbolImage(name, points: side)
    let weighted = symbol?.applyingSymbolConfiguration(.init(font: font.withSize(side))) ?? symbol
    return weighted?.withTintColor(ink, renderingMode: .alwaysOriginal)
  }

  func refuseAtoms() { refuse("Invalid Markdown atom data") }

  func loadAtomPicture(
    _ paint: AtomPaint, _ side: CGFloat, _ scale: CGFloat, _ done: @escaping (UIImage?) -> Void
  ) {
    let pixels = CGSize(width: side * scale, height: side * scale)
    let loaded = { (result: Result<LoadedImage, Error>) in done(try? result.get().image) }
    if paint.icon == 1 {
      imageLoader.loadAsset(paint.picture, pixels: pixels, done: loaded)
    } else if let url = URL(string: paint.picture) {
      imageLoader.load(url, pixels: pixels, fit: 0, scale: scale, done: loaded)
    } else {
      done(nil)
    }
  }
}

@MainActor func redrawAtoms(_ view: UIView) { view.setNeedsDisplay() }

@MainActor func readsRightToLeft(_ view: UIView) -> Bool {
  view.effectiveUserInterfaceLayoutDirection == .rightToLeft
}

/// The selected text of a group, whose range is in its document. Each paragraph comes with its
/// place there.
func copiedText(
  _ text: String, _ range: NSRange, _ paragraphs: () -> [(NSAttributedString, Int)]
) -> String {
  let result = NSMutableString(string: text)
  for (text, start) in paragraphs().reversed() {
    let cut = NSIntersectionRange(range, NSRange(location: start, length: text.length))
    guard cut.length > 0 else { continue }
    let source = atomSource(text, NSRange(location: cut.location - start, length: cut.length))
    let place = NSRange(location: cut.location - range.location, length: cut.length)
    result.replaceCharacters(in: place, with: source)
  }
  return result as String
}

/// Turns each pill to the direction of the whole paragraph that its text has become a part of.
@MainActor func directAtoms(_ text: NSMutableAttributedString, _ view: UIView?) {
  let all = NSRange(location: 0, length: text.length)
  text.enumerateAttribute(.attachment, in: all) { value, range, _ in
    guard let pill = value as? AtomPill, pill.paint.direction == 0,
      readsFromRight(text, range.location, view) != pill.rtl
    else { return }
    text.addAttribute(.attachment, value: pill.turned(!pill.rtl), range: range)
  }
}

/// Puts each pill in the place of its label.
@MainActor func atomText(
  _ host: SessionView, _ id: UInt32, _ content: NSAttributedString, _ view: UIView
) -> NSAttributedString {
  guard let snapshot = host.snapshot else { return content }
  guard let rows = atomRows(snapshot, id, content.length) else {
    host.refuseAtoms()
    return content
  }
  guard !rows.isEmpty else { return content }
  let places = rows.compactMap { row -> AtomPlace? in
    let attributes = content.attributes(at: row.range.location, effectiveRange: nil)
    guard let font = attributes[.font] as? UIFont else { return nil }
    let label = content.attributedSubstring(from: row.range).string
    return (row.range, AtomPill(label, font, row.room, row.paint, in: host, view), attributes)
  }
  // A pill that stays keeps its picture while the words around it change.
  let shown = (view as? UILabel)?.attributedText ?? (view as? UITextView)?.textStorage
  var held: [AtomPill] = []
  shown?.enumerateAttribute(
    .attachment, in: NSRange(location: 0, length: shown?.length ?? 0)
  ) { value, _, _ in
    if let pill = value as? AtomPill { held.append(pill) }
  }
  let result = NSMutableAttributedString(attributedString: content)
  result.place(places, view, keeping: held)
  return result
}

@MainActor func placeAtoms(
  _ host: SessionView, _ id: UInt32, _ content: NSMutableAttributedString?, _ view: UIView
) {
  if let content { content.setAttributedString(atomText(host, id, content, view)) }
}
