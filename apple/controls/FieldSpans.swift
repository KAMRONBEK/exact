#if canImport(UIKit)
  import UIKit
  typealias FieldFace = UIFont
  typealias FieldColour = UIColor
#else
  import AppKit
  typealias FieldFace = NSFont
  typealias FieldColour = NSColor
#endif

func fieldSpans(_ wire: String, radius: (Int, CGFloat) -> Void = { _, _ in })
  -> [ExactSceneFieldSpan]?
{
  let width = MemoryLayout<ExactSceneFieldSpan>.stride
  guard let data = Data(base64Encoded: wire) else { return nil }
  return data.withUnsafeBytes { bytes in
    var spans = [ExactSceneFieldSpan]()
    spans.reserveCapacity(bytes.count / width)
    var offset = 0
    while offset < bytes.count {
      guard offset + width <= bytes.count else { return nil }
      let span = bytes.loadUnaligned(fromByteOffset: offset, as: ExactSceneFieldSpan.self)
      offset += width
      if span.flags & 32 != 0 {
        guard offset + 4 <= bytes.count else { return nil }
        let value = bytes.loadUnaligned(fromByteOffset: offset, as: Float.self)
        guard value.isFinite && value >= 0 else { return nil }
        radius(spans.count, CGFloat(value))
        offset += 4
      }
      spans.append(span)
    }
    return spans
  }
}

/// A paint belongs to the matching Text row in one snapshot. Any character edit
/// ends that match, including an edit that leaves all the offsets in bounds.
@MainActor final class FieldPaint: NSObject {
  private weak var layout: NSTextLayoutManager?
  private(set) var spans: [ExactSceneFieldSpan] = []
  private var fills: [(NSRange, Int, CGFloat, FieldColour)] = []
  private var background: CALayer?
  private(set) var current = true

  init(
    _ decoded: [ExactSceneFieldSpan], _ radii: [Int: CGFloat],
    _ storage: NSTextStorage, _ layout: NSTextLayoutManager,
    _ colour: (UInt32, UInt32) -> FieldColour
  ) {
    var spans = decoded
    self.layout = layout
    super.init()
    if !radii.isEmpty {
      background = CALayer()
      // Resolve all the backgrounds together so a later colour wins even across a rounded edge.
      var covered = IndexSet()
      for index in spans.indices.reversed() where spans[index].flags & 2 != 0 {
        let span = spans[index]
        spans[index].flags &= ~2
        guard span.start < span.end, Int(span.end) <= storage.length else { continue }
        let range = Int(span.start)..<Int(span.end)
        let ink = colour(span.background_light, span.background_dark)
        for part in IndexSet(integersIn: range).subtracting(covered).rangeView {
          fills.append((NSRange(part), index, radii[index] ?? 0, ink))
        }
        covered.insert(integersIn: range)
      }
    }
    self.spans = spans
    NotificationCenter.default.addObserver(
      self, selector: #selector(edited), name: NSTextStorage.didProcessEditingNotification,
      object: storage)
  }

  @objc private func edited(_ note: Notification) {
    if (note.object as? NSTextStorage)?.editedMask.contains(.editedCharacters) == true {
      clear()
    }
  }

  func clear() {
    guard current else { return }
    current = false
    NotificationCenter.default.removeObserver(self)
    background?.removeFromSuperlayer()
    if let layout { layout.invalidateRenderingAttributes(for: layout.documentRange) }
  }

  func place(
    in layer: CALayer?, at origin: CGPoint, resolve: (FieldColour) -> CGColor = { $0.cgColor }
  ) {
    guard current, let background, let layer, let layout, let content = layout.textContentManager
    else { return }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    if background.superlayer !== layer { layer.insertSublayer(background, at: 0) }
    background.position = origin
    let layers = background.sublayers ?? []
    var count = 0
    func segments(_ range: NSRange, _ draw: (CGRect) -> Void) {
      guard let a = content.location(content.documentRange.location, offsetBy: range.location),
        let b = content.location(a, offsetBy: range.length),
        let text = NSTextRange(location: a, end: b)
      else { return }
      var previous: CGRect?
      layout.enumerateTextSegments(in: text, type: .standard, options: [.rangeNotRequired]) {
        _, rect, _, _ in
        // TextKit can report the final segment twice. A translucent fill must paint once.
        guard !rect.isEmpty, previous != rect else { return true }
        previous = rect
        draw(rect)
        return true
      }
    }
    // Match a clipped piece to the visual ends of its original line. Logical
    // start and end can lie on either side of a right-to-left run.
    var original: Int?
    var lines: [CGFloat: CGRect] = [:]
    for (range, index, radius, colour) in fills {
      let fill = resolve(colour)
      if radius > 0 && range != spans[index].range && original != index {
        original = index
        lines.removeAll(keepingCapacity: true)
        segments(spans[index].range) { line in
          lines[line.minY] = (lines[line.minY] ?? .null).union(line)
        }
      }
      segments(range) { rect in
        let chip: CALayer
        if count < layers.count {
          chip = layers[count]
        } else {
          chip = CALayer()
          background.addSublayer(chip)
        }
        chip.frame = rect
        let r = min(radius, rect.width / 2, rect.height / 2)
        let line = original == index ? lines[rect.minY] ?? rect : rect
        let left = rect.minX == line.minX
        let right = rect.maxX == line.maxX
        chip.cornerRadius = left && right ? r : 0
        if left != right {
          // Move the mask's other two corners beyond the cut.
          let mask = chip.mask ?? CALayer()
          var bounds = chip.bounds
          if right { bounds.origin.x -= r }
          bounds.size.width += r
          mask.frame = bounds
          mask.cornerRadius = r
          mask.backgroundColor = CGColor(gray: 0, alpha: 1)
          chip.mask = mask
        } else {
          chip.mask = nil
        }
        chip.backgroundColor = fill
        count += 1
      }
    }
    for layer in layers.dropFirst(count) { layer.removeFromSuperlayer() }
  }
}

extension ExactSceneFieldSpan {
  var range: NSRange { NSRange(location: Int(start), length: Int(end) - Int(start)) }

  @MainActor func paint(
    _ colour: (UInt32, UInt32) -> Any, _ add: (NSAttributedString.Key, Any) -> Void
  ) {
    if flags & 1 != 0 { add(.foregroundColor, colour(light, dark)) }
    if flags & 2 != 0 { add(.backgroundColor, colour(background_light, background_dark)) }
    if flags & 8 != 0 { add(.underlineStyle, NSUnderlineStyle.single.rawValue) }
    if flags & 16 != 0 { add(.strikethroughStyle, NSUnderlineStyle.single.rawValue) }
  }
}

extension NSTextLayoutManager {
  @MainActor func paintField(
    _ spans: [ExactSceneFieldSpan], _ length: Int, _ fragment: NSTextRange?,
    _ colour: (UInt32, UInt32) -> Any
  ) {
    guard let content = textContentManager else { return }
    let origin = content.documentRange.location
    for span in spans {
      let end = min(Int(span.end), length)
      guard Int(span.start) < end,
        let a = content.location(origin, offsetBy: Int(span.start)),
        let b = content.location(origin, offsetBy: end),
        var range = NSTextRange(location: a, end: b)
      else { continue }
      if let fragment {
        guard let part = range.intersection(fragment) else { continue }
        range = part
      }
      span.paint(colour) { key, value in
        addRenderingAttribute(key, value: value, for: range)
      }
    }
  }
}

/// Confirming the same candidate can skip both edit and selection callbacks.
@MainActor enum FieldPaintCompletion {
  private static let key = unsafeBitCast(FieldPaintCompletion.self, to: UnsafeRawPointer.self)

  static func observer(_ editor: AnyObject) -> CFRunLoopObserver? {
    objc_getAssociatedObject(editor, key).map { $0 as! CFRunLoopObserver }
  }

  static func cancel(_ editor: AnyObject) {
    if let previous = observer(editor) {
      CFRunLoopObserverInvalidate(previous)
      objc_setAssociatedObject(editor, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  static func watch<Editor: AnyObject>(
    _ editor: Editor, marked: @escaping (Editor) -> Bool, repaint: @escaping (Editor) -> Void
  ) {
    guard objc_getAssociatedObject(editor, key) == nil else { return }
    let observer = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 0
    ) { [weak editor] observer, _ in
      guard let editor else { return CFRunLoopObserverInvalidate(observer) }
      guard !marked(editor) else { return }
      cancel(editor)
      repaint(editor)
    }
    objc_setAssociatedObject(editor, key, observer, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
  }
}

/// Resolve the weight by family. Copying the descriptor can pin the old PostScript face.
private func fieldFace(_ base: FieldFace, _ flags: UInt32) -> FieldFace {
  var font = base as CTFont
  let weight = flags >> 10
  if weight != 0 {
    let weights: [FieldFace.Weight] = [
      .ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black,
    ]
    let index = min(8, max(0, CGFloat(weight) / 100 - 1))
    let low = weights[Int(index)].rawValue
    let high = weights[min(8, Int(index) + 1)].rawValue
    let descriptor = CTFontDescriptorCreateWithAttributes(
      [
        kCTFontFamilyNameAttribute: CTFontCopyFamilyName(font),
        kCTFontTraitsAttribute: [kCTFontWeightTrait: low + (high - low) * (index - floor(index))],
      ] as CFDictionary)
    font = CTFontCreateWithFontDescriptor(descriptor, base.pointSize, nil)
  }
  let style = flags & 768
  let italic = style == 0 ? CTFontGetSymbolicTraits(base).contains(.traitItalic) : style == 512
  return
    (CTFontCreateCopyWithSymbolicTraits(font, 0, nil, italic ? .traitItalic : [], .traitItalic)
    ?? font) as FieldFace
}

/// Only a changed font should invalidate a paragraph. Compare against the runs TextKit
/// moved with the edit, including any characters that inherited the preceding font.
@MainActor func applyFieldFonts(
  _ storage: NSTextStorage, _ base: FieldFace, _ spans: [ExactSceneFieldSpan],
  resolve: (UInt32, UInt32?) -> FieldFace? = { _, _ in nil }
) {
  func runFace(_ flags: UInt32) -> FieldFace {
    let style = (flags >> 8) & 3
    let weight = flags >> 10
    let face = resolve(weight, style == 0 ? nil : style - 1) ?? fieldFace(base, flags)
    // Keep the field's other axes when a face change resets them to their defaults.
    guard var axes = CTFontCopyVariation(base) as? [NSNumber: NSNumber] else { return face }
    if weight != 0 { axes.removeValue(forKey: 0x7767_6874) }  // wght
    if style != 0 {
      axes.removeValue(forKey: 0x6974_616C)  // ital
      axes.removeValue(forKey: 0x736C_6E74)  // slnt
    }
    guard !axes.isEmpty else { return face }
    let current = CTFontCopyVariation(face) as? [NSNumber: NSNumber] ?? [:]
    axes.merge(current) { value, _ in value }
    let descriptor = CTFontDescriptorCreateWithAttributes(
      [kCTFontVariationAttribute: axes] as CFDictionary)
    return CTFontCreateCopyWithAttributes(face, 0, nil, descriptor) as FieldFace
  }

  var events: [Int: [Int]] = [storage.length: []]
  for (i, span) in spans.enumerated() where span.flags >= 256 {
    guard span.start < span.end, Int(span.end) <= storage.length else { continue }
    events[Int(span.start), default: []].append(i)
    events[Int(span.end), default: []].append(i)
  }
  var styles = IndexSet()
  var weights = IndexSet()
  var faces: [UInt32: FieldFace] = [0: base]
  var start = 0
  for end in events.keys.sorted() {
    if end > start {
      let style = styles.last.map { spans[$0].flags & 768 } ?? 0
      let weight = weights.last.map { spans[$0].flags & ~1023 } ?? 0
      let flags = style | weight
      let face = faces[flags] ?? runFace(flags)
      faces[flags] = face
      let range = NSRange(location: start, length: end - start)
      storage.enumerateAttribute(.font, in: range) { current, part, _ in
        if current as? FieldFace != face { storage.addAttribute(.font, value: face, range: part) }
      }
    }
    for i in events[end]! {
      if spans[i].start == end {
        if spans[i].flags & 768 != 0 { styles.insert(i) }
        if spans[i].flags >= 1024 { weights.insert(i) }
      } else {
        styles.remove(i)
        weights.remove(i)
      }
    }
    start = end
  }
}

extension NSMutableAttributedString {
  @MainActor func paintSpans(
    _ spans: [ExactSceneFieldSpan], _ colour: (UInt32, UInt32) -> Any
  ) {
    for span in spans where span.start < span.end && Int(span.end) <= length {
      span.paint(colour) { key, value in addAttribute(key, value: value, range: span.range) }
    }
  }
}
