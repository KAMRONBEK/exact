import CoreText
import ObjectiveC
import UIKit

/// UIKit gestures, ink and accessibility for Tier-2 glyphs (LLP 1186.003 D4).
class GlyphTextView: UIView, UIEditMenuInteractionDelegate, UIGestureRecognizerDelegate {
  typealias DecodedLine = ExglWire.DecodedLine

  weak var host: SessionView?
  private var highlights: [ExglWire.Ink] = []
  private var inlineInks: [ExglWire.Ink] = []
  private var wireString: String = ""
  private var inkColor: UIColor = .label
  private(set) var document = ExglWire.DecodedDocument.empty
  var decodedLines: [DecodedLine] { document.lines }
  private var sourceText: String { document.sourceText }

  /// Selected UTF-8 byte range inside `sourceText`, or `nil` when nothing is selected.
  private(set) var selectedRange: Range<Int>? {
    didSet {
      if oldValue != selectedRange {
        if selectedRange != nil { prepareSelection() }
        accessibilityValue = document.text(in: selectedRange)
        setNeedsDisplay()
      }
    }
  }
  private var selectionAnchor: Int?
  private var editMenu: UIEditMenuInteraction?

  override init(frame: CGRect) {
    super.init(frame: frame)
    backgroundColor = .clear
    isOpaque = false
    contentMode = .redraw
    isUserInteractionEnabled = true
    isAccessibilityElement = true
    accessibilityTraits = .staticText

    // With this renderer a text that a person may select is a paragraph of UIKit's.
    #if !UNIFORM
      let longPress = UILongPressGestureRecognizer(
        target: self, action: #selector(handleLongPress(_:)))
      longPress.minimumPressDuration = 0.28
      longPress.delegate = self
      addGestureRecognizer(longPress)
    #endif
  }

  /// Adds what only selected text needs. A long page has hundreds of texts, and few are ever selected.
  private func prepareSelection() {
    guard editMenu == nil else { return }
    let tap = UITapGestureRecognizer(target: self, action: #selector(handleTap(_:)))
    tap.cancelsTouchesInView = false
    addGestureRecognizer(tap)

    let menu = UIEditMenuInteraction(delegate: self)
    addInteraction(menu)
    editMenu = menu
  }

  required init?(coder: NSCoder) {
    preconditionFailure("create GlyphTextView programmatically")
  }

  override var canBecomeFirstResponder: Bool { true }

  private static func rgba(_ n: UInt32) -> UIColor {
    UIColor(
      red: CGFloat(n >> 24 & 255) / 255, green: CGFloat(n >> 16 & 255) / 255,
      blue: CGFloat(n >> 8 & 255) / 255, alpha: CGFloat(n & 255) / 255)
  }

  static func packedColor(_ light: UInt32, _ dark: UInt32) -> UIColor {
    UIColor { rgba($0.userInterfaceStyle == .dark ? dark : light) }
  }

  func resetRecycledGlyphText() {
    highlights = []
    inlineInks = []
    wireString = ""
    document = .empty
    accessibilityLabel = nil
    inkColor = .label
    setNeedsDisplay()
    clearSelection()
  }

  // EXGL carries UTF-8 offsets, but a paint-only change can leave the wire unchanged.
  private static func inlinePaint(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) -> (
    highlights: [ExglWire.Ink], inks: [ExglWire.Ink]
  ) {
    var highlights: [ExglWire.Ink] = []
    var inks: [ExglWire.Ink] = []
    #if APPEARANCE
      snapshot.visitGlyphTexts(id) { child, bytes in
        if let pair = platformWordBackground(host, snapshot, child, in: id) {
          if (pair.0 | pair.1) & 255 != 0 {
            highlights.append(.init(bytes: bytes, light: pair.0, dark: pair.1))
          }
        } else if let paint: ExactScenePaint = snapshot.row(child, .paint),
          (paint.background_light | paint.background_dark) & 255 != 0
        {
          let pair = systemPair(host, paint.background_light, paint.background_dark)
          highlights.append(.init(bytes: bytes, light: pair.0, dark: pair.1))
        }
        if let ink: ExactSceneTextColour = snapshot.row(child, .textcolour) {
          let pair =
            platformPair(host, snapshot, child, true) ?? systemPair(host, ink.light, ink.dark)
          inks.add(bytes, pair.0, pair.1)
        }
      }
    #endif
    return (highlights, inks)
  }

  func apply(wire: String, ink: UIColor, host: SessionView, snapshot: Snapshot, id: UInt32) {
    self.host = host
    host.ensureTier2EnvironmentObserver()
    let next = Self.inlinePaint(host, snapshot, id)
    if wire == wireString && ink == inkColor && next == (highlights, inlineInks) { return }
    (highlights, inlineInks) = next
    inkColor = ink
    if wire != wireString {
      let old = sourceText
      wireString = wire
      document = ExglWire.decodeWire(wire) ?? .empty
      accessibilityLabel = sourceText.isEmpty ? nil : sourceText
      // Reflow keeps the selection. New text must not expose the old selected word to VoiceOver.
      if selectedRange != nil, !old.utf8.elementsEqual(sourceText.utf8) { clearSelection() }
      setNeedsLayout()
    }
    setNeedsDisplay()
  }

  /// In a gap, choose the next word. Beyond the last word, select the paragraph.
  func wordRange(around byteOffset: Int) -> Range<Int> {
    let bytes = sourceText.utf8
    var range = 0..<bytes.count
    let offset = min(max(byteOffset, 0), bytes.count)
    sourceText.enumerateSubstrings(
      in: sourceText.startIndex..<sourceText.endIndex, options: [.byWords, .substringNotRequired]
    ) { _, word, _, stop in
      let end = bytes.distance(from: bytes.startIndex, to: word.upperBound)
      guard end >= offset else { return }
      range = bytes.distance(from: bytes.startIndex, to: word.lowerBound)..<end
      stop = true
    }
    return range
  }

  fileprivate func clearSelection() {
    selectedRange = nil
    selectionAnchor = nil
    editMenu?.dismissMenu()
  }

  @objc private func handleTap(_ gr: UITapGestureRecognizer) {
    if selectedRange != nil { clearSelection() }
  }

  private func showMenu(fallback: CGPoint? = nil) {
    guard let sel = selectedRange, !sel.isEmpty else { return }
    let rect = document.selectionRects(for: sel).first
    guard let point = rect.map({ CGPoint(x: $0.midX, y: $0.minY) }) ?? fallback else { return }
    editMenu?.presentEditMenu(with: UIEditMenuConfiguration(identifier: nil, sourcePoint: point))
  }

  @objc private func handleLongPress(_ gr: UILongPressGestureRecognizer) {
    let pt = gr.location(in: self)
    switch gr.state {
    case .began:
      guard let offset = document.hitTestCharacter(at: pt, clampVertical: false) else { return }
      let word = wordRange(around: offset)
      guard !word.isEmpty else { return }
      becomeFirstResponder()
      selectionAnchor = word.lowerBound
      selectedRange = word
      UIImpactFeedbackGenerator(style: .light).impactOccurred()
    case .changed:
      if let anchor = selectionAnchor, let cur = document.hitTestCharacter(at: pt), cur != anchor {
        selectedRange = min(anchor, cur)..<max(anchor, cur)
      }
    case .ended:
      showMenu(fallback: pt)
    case .cancelled, .failed:
      selectionAnchor = nil
    default:
      break
    }
  }

  override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
    if action == #selector(copy(_:)) {
      return document.text(in: selectedRange) != nil
    }
    if action == #selector(selectAll(_:)) {
      return !sourceText.isEmpty
    }
    return super.canPerformAction(action, withSender: sender)
  }

  override func copy(_ sender: Any?) {
    if let text = document.text(in: selectedRange) { UIPasteboard.general.string = text }
    clearSelection()
  }

  override func selectAll(_ sender: Any?) {
    guard !sourceText.isEmpty else { return }
    selectedRange = 0..<sourceText.utf8.count
    showMenu()
  }

  func editMenuInteraction(
    _ interaction: UIEditMenuInteraction,
    targetRectFor configuration: UIEditMenuConfiguration
  ) -> CGRect {
    selectedRange.flatMap { document.selectionRects(for: $0).first }
      ?? CGRect(origin: configuration.sourcePoint, size: .zero)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    layGlyphControls(self)
  }

  // A long press on a control belongs to the control, not to the selection.
  func gestureRecognizer(_: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    !(touch.view is UIControl)
  }

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if previous?.accessibilityContrast != traitCollection.accessibilityContrast,
      let id = UInt32(exactly: tag), host?.views[id] === self
    {
      host?.syncGlyphTextFace(id)
    }
    if traitCollection.hasDifferentColorAppearance(comparedTo: previous) {
      setNeedsDisplay()
    }
  }

  #if UNIFORM
    override class var layerClass: AnyClass { UniformTextLayer.self }
  #endif

  override func draw(_ rect: CGRect) {
    var at = superview
    while let view = at {
      if view is UIButton || view is UITextField { return }
      at = view.superview
    }
    guard let ctx = UIGraphicsGetCurrentContext(), let session = host?.session else { return }
    for highlight in highlights {
      let color = Self.packedColor(highlight.light, highlight.dark)
      ctx.setFillColor(color.resolvedColor(with: traitCollection).cgColor)
      ctx.fill(document.selectionRects(for: highlight.bytes))
    }
    drawSelection(in: ctx)
    Self.drawLines(
      decodedLines, in: ctx, session: session, originX: 0, originY: 0, canvasHeight: bounds.height,
      ink: inkColor.resolvedColor(with: traitCollection).cgColor, inks: inlineInks,
      dark: traitCollection.userInterfaceStyle == .dark)
  }

  func drawSelection(in ctx: CGContext) {
    guard let sel = selectedRange else { return }
    let rects = document.selectionRects(for: sel)
    guard let first = rects.first, let last = rects.last else { return }
    let tint = tintColor ?? UIColor.systemBlue
    ctx.saveGState()
    ctx.setFillColor(tint.withAlphaComponent(0.24).cgColor)
    for rect in rects {
      ctx.addPath(UIBezierPath(roundedRect: rect.insetBy(dx: -1, dy: 0), cornerRadius: 3).cgPath)
      ctx.fillPath()
    }
    ctx.setFillColor(tint.cgColor)
    ctx.fill(CGRect(x: first.minX - 1, y: first.minY, width: 2, height: first.height))
    ctx.fill(CGRect(x: last.maxX - 1, y: last.minY, width: 2, height: last.height))
    ctx.restoreGState()
  }

  static func drawLines(
    _ lines: [DecodedLine], in ctx: CGContext, session: UnsafeMutableRawPointer,
    originX: CGFloat, originY: CGFloat, canvasHeight: CGFloat, ink: CGColor,
    inks: [ExglWire.Ink] = [], dark: Bool = false
  ) {
    ExglWire.draw(
      lines, in: ctx, origin: CGPoint(x: originX, y: originY), height: canvasHeight,
      font: { exact_session_font_ref(session, $0, $1) }, ink: ink, inks: inks, dark: dark,
      color: { rgba($0).cgColor })
  }
}

@MainActor func clearGlyphSelections(_ host: SessionView) {
  for case let label as GlyphTextView in host.views.values where label.selectedRange != nil {
    label.clearSelection()
  }
}

// A paragraph with a control inside it links the concrete overload.
@inline(__always) private func layGlyphControls<T: UIView>(_: T) {}

/// Session-owned observer invalidating Tier-2 CoreText caches and layout
/// `EnvRevision` on Dynamic Type, Bold Text, locale, or font changes (`P12`).
private final class Tier2EnvironmentObserver {
  private var tokens: [NSObjectProtocol] = []

  init(host: SessionView) {
    let names: [Notification.Name] = [
      Notification.Name(kCTFontManagerRegisteredFontsChangedNotification as String),
      NSLocale.currentLocaleDidChangeNotification,
      UIContentSizeCategory.didChangeNotification,
      UIAccessibility.boldTextStatusDidChangeNotification,
    ]
    tokens = names.map { name in
      NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) {
        [weak host] _ in
        guard let host, let session = host.session else { return }
        _ = exact_session_tier2_invalidate_env(session)
        host.setNeedsLayout()
        host.take()
        for case let view as GlyphTextView in host.views.values { view.setNeedsDisplay() }
      }
    }
  }

  deinit {
    for token in tokens {
      NotificationCenter.default.removeObserver(token)
    }
  }
}

private let tier2EnvObserverKey = UnsafeRawPointer(bitPattern: 0x5432_454E)!

extension SessionView {
  func ensureTier2EnvironmentObserver() {
    if objc_getAssociatedObject(self, tier2EnvObserverKey) != nil { return }
    objc_setAssociatedObject(
      self, tier2EnvObserverKey, Tier2EnvironmentObserver(host: self),
      .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  func resetRecycledGlyphText(_ view: UIView) {
    (view as? GlyphTextView)?.resetRecycledGlyphText()
  }

  func syncGlyphTextFace(_ id: UInt32) {
    guard let view = views[id] as? GlyphTextView, let s = snapshot else { return }
    let wire = stringBytes {
      exact_snapshot_side_text(s.raw, SceneTable.glyphlines.rawValue, UInt64(id), $0)
    }
    let colour: ExactSceneTextColour? = s.row(id, .textcolour)
    let ink = labelInk(colour)
    view.apply(wire: wire, ink: ink, host: self, snapshot: s, id: id)
    bringTier2OverlayToFront()
  }
}

@inline(__always) private func platformWordBackground<T>(
  _: T, _: Snapshot, _: UInt32, in _: UInt32
) -> (UInt32, UInt32)? { nil }

private func systemPair(_: some UIView, _ light: UInt32, _ dark: UInt32) -> (UInt32, UInt32) {
  (light, dark)
}
