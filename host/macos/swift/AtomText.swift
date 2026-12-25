import AppKit

extension AtomPill {
  /// The pill's picture. `ink` is the colour of the text around it.
  func image(_ size: CGSize, _ ink: NSColor?) -> NSImage? {
    guard size.width > 0, size.height > 0 else { return NSImage() }
    return NSImage(size: size, flipped: true) { [weak self] box in
      if let context = NSGraphicsContext.current?.cgContext {
        MainActor.assumeIsolated { self?.paint(box, ink ?? .labelColor, context) }
      }
      return true
    }
  }

  @MainActor fileprivate func paint(_ box: CGRect, _ ink: NSColor, _ context: CGContext) {
    guard let host, let view else { return }
    let drawing = macViewAppearance(view)
    drawing.performAsCurrentDrawingAppearance {
      draw(
        box, in: context, host, ink, dark: macAppearanceIsDark(drawing),
        view.window?.backingScaleFactor ?? 2)
    }
  }
}

func atomColour(_ rgba: UInt32) -> NSColor { packedNSColor(rgba) }

extension NSImage {
  func paint(_ frame: CGRect) {
    draw(
      in: frame, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
  }
}

extension SessionView {
  /// A symbol in the pill's ink.
  func atomSymbol(_ name: String, _ side: CGFloat, _ font: NSFont, _ ink: NSColor) -> NSImage? {
    if let icon = macTemplateIcon(name, side, tint: ink) { return icon }
    let traits = font.fontDescriptor.object(forKey: .traits) as? [NSFontDescriptor.TraitKey: Any]
    let weight = (traits?[.weight] as? NSNumber).map { NSFont.Weight($0.doubleValue) }
    let style = NSImage.SymbolConfiguration(pointSize: side, weight: weight ?? .regular)
    return NSImage(systemSymbolName: name, accessibilityDescription: nil)?
      .withSymbolConfiguration(style.applying(.init(paletteColors: [ink])))
  }

  func refuseAtoms() { presentRefusal("Invalid Markdown atom data") }

  func loadAtomPicture(
    _ paint: AtomPaint, _ side: CGFloat, _ scale: CGFloat, _ done: @escaping (NSImage?) -> Void
  ) {
    let pixels = CGSize(width: side * scale, height: side * scale)
    let loaded = { (result: Result<MacLoadedImage, Error>) in
      done((try? result.get()).map { NSImage(cgImage: $0.cgImage, size: $0.natural) })
    }
    let loader = macWindowImages(self).loader
    if paint.icon == 1 {
      loader.loadBundledAsset(paint.picture, pixels: pixels, done: loaded)
    } else if let url = URL(string: paint.picture) {
      loader.loadRemote(url, pixels: pixels, fit: 0, done: loaded)
    } else {
      done(nil)
    }
  }
}

@MainActor func redrawAtoms(_ view: NSView) {
  (view as? SceneTextView)?.invalidateDisplay()
  view.needsDisplay = true
}

@MainActor func readsRightToLeft(_ view: NSView) -> Bool {
  view.userInterfaceLayoutDirection == .rightToLeft
}

/// A pill of a paragraph, and the place of its label in the text.
struct MacAtom: Hashable {
  /// Equal marks side by side stay apart, so each keeps its own label's range.
  fileprivate final class Mark: NSObject {
    let atom: MacAtom
    init(_ atom: MacAtom) { self.atom = atom }
  }

  fileprivate static let key = NSAttributedString.Key("MacAtom")
  private static let token = NSObject()
  fileprivate var range = NSRange()
  fileprivate let label: String, room: AtomRoom, paint: AtomPaint
  fileprivate weak var host: SessionView?

  static func == (lhs: Self, rhs: Self) -> Bool {
    lhs.range == rhs.range && lhs.label == rhs.label && lhs.room == rhs.room
      && lhs.paint == rhs.paint
  }

  func hash(into hasher: inout Hasher) { hasher.combine(label) }

  /// Puts a pill in the place of each marked label.
  @MainActor static func place(_ text: NSAttributedString, _ view: NSView) -> NSAttributedString {
    var marks: [(NSRange, Mark)] = []
    text.enumerateAttribute(key, in: NSRange(location: 0, length: text.length)) { mark, range, _ in
      if let mark = mark as? Mark { marks.append((range, mark)) }
    }
    // A pill keeps its picture while its view draws the same text again.
    let owner = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())
    let held = objc_getAssociatedObject(view, owner) as? [AtomPill] ?? []
    if marks.isEmpty {
      // The pills of this text can be in place already.
      if !held.isEmpty, !text.containsAttachments(in: NSRange(location: 0, length: text.length)) {
        objc_setAssociatedObject(view, owner, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      }
      return text
    }
    let places = marks.compactMap { range, mark -> AtomPlace? in
      var attributes = text.attributes(at: range.location, effectiveRange: nil)
      guard let font = attributes[.font] as? NSFont else { return nil }
      attributes[key] = nil
      let atom = mark.atom
      return (
        range, AtomPill(atom.label, font, atom.room, atom.paint, in: atom.host, view), attributes
      )
    }
    let result = NSMutableAttributedString(attributedString: text)
    let pills = result.place(places, view, keeping: held)
    objc_setAssociatedObject(view, owner, pills, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return result
  }
}

/// A paragraph's text with its pills.
struct MacJoinedText: Hashable {
  fileprivate let text: String, atoms: [MacAtom]
  /// What assistive technology reads, where it differs from the text shown.
  fileprivate let spoken: String?
}

/// Reads the pills of a paragraph's texts in the order of its runs.
struct MacAtoms {
  private var found: [(run: Int, atom: MacAtom)] = []
  private var spoken: String?
  // The text that is read now, and how many bytes the paragraph had before it.
  private var rows: ArraySlice<AtomRow> = []
  private var source: NSString = ""
  private var name: String?
  private var start = 0, shown = 0
  private weak var host: SessionView?

  @MainActor fileprivate mutating func open(
    _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String, _ content: String
  ) {
    (source, start, shown, self.host) = (text as NSString, 0, content.utf8.count, host)
    let read = atomRows(snapshot, id, source.length)
    if read == nil { host.refuseAtoms() }
    rows = ArraySlice(read ?? [])
    name = rows.isEmpty ? nil : snapshot.name(id)
  }

  fileprivate mutating func next(_ length: Int, _ run: Int) {
    guard let row = rows.first else { return }
    if row.range.location == start {
      rows.removeFirst()
      let label = source.substring(with: row.range)
      found.append((run, MacAtom(label: label, room: row.room, paint: row.paint, host: host)))
    }
    start += length
  }

  fileprivate mutating func close(_ content: String) {
    let added = content.utf8.dropFirst(shown)
    if let name {
      let gap = shown > 0 && added.first == 32 ? " " : ""
      spoken = (spoken ?? String(decoding: content.utf8.prefix(shown), as: UTF8.self)) + gap + name
    } else if spoken != nil {
      spoken! += String(decoding: added, as: UTF8.self)
    }
  }

  fileprivate func joined(_ content: String, _ lengths: [Int]) -> MacJoinedText {
    let atoms = found.compactMap { run, atom -> MacAtom? in
      guard lengths[run] > 0 else { return nil }
      var atom = atom
      atom.range = NSRange(location: lengths[..<run].reduce(0, +), length: lengths[run])
      return atom
    }
    return MacJoinedText(text: content, atoms: atoms, spoken: spoken)
  }
}

@MainActor func openAtoms(
  _ atoms: inout MacAtoms, _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String,
  _ content: String
) { atoms.open(host, snapshot, id, text, content) }

func nextAtom(_ atoms: inout MacAtoms, _ length: Int, _ run: Int) { atoms.next(length, run) }

func closeAtoms(_ atoms: inout MacAtoms, _ content: String) { atoms.close(content) }

func joinAtoms(_ content: String, _ atoms: MacAtoms, _ lengths: () -> [Int]) -> MacJoinedText {
  atoms.joined(content, lengths())
}

func shownText(_ joined: MacJoinedText?) -> String? { joined?.text }
func shownText(_ joined: MacJoinedText) -> String { joined.text }

func markAtoms(_ text: NSMutableAttributedString, _ joined: MacJoinedText) {
  for atom in joined.atoms {
    text.addAttribute(MacAtom.key, value: MacAtom.Mark(atom), range: atom.range)
  }
}

/// What a paragraph with a named pill is called.
@MainActor func atomSpeech(_ view: SceneTextView) -> String? { view.label?.runs.joined?.spoken }

/// A bitmap that waits for a picture is not shared with other views.
func waitsForAtoms(_ runs: MacInlineRuns) -> Bool {
  runs.joined?.atoms.contains { $0.paint.icon < 2 } == true
}

@MainActor func placeAtoms(_ text: NSAttributedString, _ view: NSView) -> NSAttributedString {
  MacAtom.place(text, view)
}

/// The paragraph as Core Text measures it.
func adviseAtoms(_ text: NSMutableAttributedString) { text.setAttributedString(atomAdvances(text)) }

/// The paragraph as Core Text lays it out in lines as wide as this box.
@MainActor func atomLines(_ text: NSAttributedString, _ view: NSView, _ box: CGRect)
  -> NSAttributedString
{ atomAdvances(MacAtom.place(text, view), within: box.width) }

/// Draws the pills of a line, which starts at the context's text position. The context's y grows
/// upward.
@MainActor func drawAtoms(_ line: CTLine, _ text: CGRect, _ context: CGContext) {
  let origin = context.textPosition
  for run in CTLineGetGlyphRuns(line) as! [CTRun] {
    let attributes = CTRunGetAttributes(run) as NSDictionary
    guard let pill = attributes[NSAttributedString.Key.attachment] as? AtomPill else { continue }
    let ink = attributes[NSAttributedString.Key.foregroundColor] as? NSColor
    var places = [CGPoint](repeating: .zero, count: CTRunGetGlyphCount(run))
    CTRunGetPositions(run, CFRange(), &places)
    let box = pill.place(text.width)
    for place in places {
      NSGraphicsContext.saveGraphicsState()
      defer { NSGraphicsContext.restoreGraphicsState() }
      context.translateBy(x: origin.x + place.x, y: origin.y + box.maxY)
      context.scaleBy(x: 1, y: -1)
      NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
      pill.paint(CGRect(origin: .zero, size: box.size), ink ?? .labelColor, context)
      context.scaleBy(x: 1, y: -1)
      context.translateBy(x: -origin.x - place.x, y: -origin.y - box.maxY)
    }
    // Drawing a label moves the text position, which the graphics state does not keep.
    (context.textMatrix, context.textPosition) = (.identity, origin)
  }
}
