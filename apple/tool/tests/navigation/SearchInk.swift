import UIKit

private let stack = "بَّْٰٓ"

@MainActor
private func referenceInk(_ field: UITextField) -> Int {
  let label = UILabel(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
  label.textColor = .red
  label.font = field.font
  label.text = stack
  return ink(label).count
}

// Count only the red ink, excluding the magnifier, clear button and background.
@MainActor
private func ink(_ view: UIView) -> (count: Int, bottom: Int) {
  view.layoutIfNeeded()
  let format = UIGraphicsImageRendererFormat()
  format.preferredRange = .standard
  let image = UIGraphicsImageRenderer(
    bounds: view.bounds.insetBy(dx: 0, dy: -20), format: format
  ).image { view.layer.render(in: $0.cgContext) }.cgImage!
  let data = image.dataProvider!.data!
  let bytes = CFDataGetBytePtr(data)!
  var count = 0
  var bottom = 0
  for y in 0..<image.height {
    let row = bytes + y * image.bytesPerRow
    for x in 0..<image.width where abs(Int(row[x * 4]) - Int(row[x * 4 + 2])) >= 128 {
      count += 1
      bottom = y
    }
  }
  return (count, bottom)
}

@MainActor
private func checkHintSwap(_ field: UISearchTextField) {
  let fresh = UISearchTextField(frame: field.bounds)
  fresh.font = field.font
  fresh.placeholder = "Search"
  let original = fresh.placeholderRect(forBounds: fresh.bounds)
  func show(_ hint: String) {
    field.attributedPlaceholder = nil
    field.placeholder = hint
    fitSearchLine(field)
    field.layoutIfNeeded()
  }
  func checkPlain() {
    let rect = field.placeholderRect(forBounds: field.bounds)
    precondition(
      rect.minY == original.minY && rect.height == original.height,
      "plain hint kept the tall line: \(rect) instead of \(original)")
  }
  show("Search")
  checkPlain()
  for hint in [stack, "ป้ายชื่อ"] {
    show(hint)
    show("Search")
    checkPlain()
  }
  show(stack)
  field.text = "a"
  fitSearchLine(field)
  // A coloured replacement omits the paragraph, but UIKit still reuses the label's line.
  field.attributedPlaceholder = NSAttributedString(
    string: "Search", attributes: [.foregroundColor: UIColor.red, .kern: 2])
  field.text = ""
  fitSearchLine(field)
  checkPlain()
  let attributes = field.attributedPlaceholder!.attributes(at: 0, effectiveRange: nil)
  precondition(
    attributes[.foregroundColor] as? UIColor == .red && attributes[.kern] as? CGFloat == 2,
    "restoring the hint changed its colour or spacing")
}

@MainActor
func checkSearchInk() {
  let host = SessionView()
  let scene = Snapshot()
  host.snapshot = scene
  let source = UIViewController()
  host.controllers[1] = source
  var touched = Set<UInt32>()
  var gates = Set<UInt32>()
  var geometry = [UInt32]()
  prepareHeaderSearch(host, scene, Revision(), true, &touched, &gates, &geometry)
  let bar = source.navigationItem.searchController!.searchBar
  let field = bar.searchTextField
  field.text = stack
  fitSearchLine(field)
  let window = UIWindow(frame: UIScreen.main.bounds)
  window.rootViewController = UIViewController()
  window.makeKeyAndVisible()
  defer { window.isHidden = true }
  bar.frame = CGRect(x: 0, y: 100, width: 350, height: 56)
  window.rootViewController!.view.addSubview(bar)
  bar.layoutIfNeeded()
  field.tintColor = .clear
  field.textColor = .red
  let full = referenceInk(field)
  func enter(_ text: String) {
    field.text = text
    bar.delegate!.searchBar!(bar, textDidChange: text)
    bar.layoutIfNeeded()
  }
  // The dot below the unaccented letter marks the original baseline.
  let mounted = ink(field)
  enter("ب")
  let plain = ink(field)
  precondition(
    mounted.count == full && abs(mounted.bottom - plain.bottom) <= 1,
    "search missed its first resize")
  let frame = field.frame
  let icon = field.leftView?.frame
  func verify(_ state: String) {
    let actual = ink(field)
    precondition(
      full > plain.count && actual.count == full, "\(state) shows \(actual.count) of \(full)")
    precondition(abs(actual.bottom - plain.bottom) <= 1, "\(state) moved the baseline")
    precondition(field.frame == frame && field.leftView?.frame == icon, "\(state) moved search")
  }
  enter(stack)
  verify("query")
  precondition(field.becomeFirstResponder())
  verify("focused query")
  enter("")
  let caret = field.caretRect(for: field.endOfDocument)
  field.attributedPlaceholder = NSAttributedString(
    string: stack, attributes: [.foregroundColor: UIColor.red])
  fitSearchLine(field)
  verify("assigned hint")
  var writes = 0
  let alignment = field.observe(\.contentVerticalAlignment) { _, _ in writes += 1 }
  let position = bar.observe(\.searchTextPositionAdjustment) { _, _ in writes += 1 }
  fitSearchLine(field)
  alignment.invalidate()
  position.invalidate()
  precondition(writes == 0, "unchanged hint repositioned the editor")
  precondition(field.caretRect(for: field.endOfDocument) == caret, "hint moved the empty caret")
  enter(stack)
  enter("")
  verify("hint after clearing")
  enter("ب")
  precondition(ink(field) == plain, "cleared query kept the raised line")
  enter("")
  checkHintSwap(field)
  field.resignFirstResponder()

  // The fallback glyph needs the same ascent in both fonts, but their baselines differ.
  field.font = UIFont(name: "AmericanTypewriter", size: 12)!
  enter(stack)
  field.font = UIFont(name: "MarkerFelt-Wide", size: 12)!
  fitSearchLine(field)
  let changed = ink(field)
  enter("ب")
  enter(stack)
  precondition(ink(field) == changed, "font change left the old baseline")

  let events = bar.delegate as! SearchEvents
  let replacement = UISearchBar()
  precondition(events.current(replacement) === host)
  let line = field.defaultTextAttributes[.paragraphStyle] as? NSParagraphStyle
  precondition(
    field.contentVerticalAlignment == .center && (line?.minimumLineHeight ?? 0) == 0,
    "retired search retained the raised line")
}

@MainActor
func checkToolbarInk(_ bar: UISearchBar) {
  let field = bar.searchTextField
  let query = field.text
  let color = field.textColor
  field.textColor = .red
  field.text = "ب"
  let dot = ink(field)
  field.text = stack
  fitSearchLine(field)
  let actual = ink(field)
  precondition(
    actual.count > dot.count && actual.count == referenceInk(field)
      && abs(actual.bottom - dot.bottom) <= 1, "compact query lost ink or moved")
  field.textColor = color
  field.text = ""
  fitSearchLine(field)
  func caret() -> CGFloat {
    field.convert(field.caretRect(for: field.endOfDocument), from: field.textInputView).minY
  }
  field.layoutIfNeeded()
  let plain = caret()
  field.placeholder = stack
  fitSearchLine(field)
  field.layoutIfNeeded()
  let hint = field.attributedPlaceholder
  precondition(
    (hint?.attribute(.baselineOffset, at: 0, effectiveRange: nil) as? CGFloat ?? 0) > 0,
    "uncoloured hint lost its marks")
  precondition(
    field.contentVerticalAlignment == .bottom && bar.searchTextPositionAdjustment.vertical < 0,
    "compact hint kept the centered line")
  precondition(abs(caret() - plain) < 0.5, "compact hint moved the caret")
  field.text = "a"
  fitSearchLine(field)
  precondition(
    field.contentVerticalAlignment == .center && bar.searchTextPositionAdjustment.vertical == 0,
    "ordinary query kept the compact offset")
  field.text = ""
  fitSearchLine(field)
  precondition(field.contentVerticalAlignment == .bottom, "clearing lost the compact hint")
  checkHintSwap(field)
  field.placeholder = nil
  field.text = query
  fitSearchLine(field)
}
