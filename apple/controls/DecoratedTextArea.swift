import UIKit

@MainActor func textAreaEdited(_ area: SceneTextArea) {
  (area as? DecoratedTextArea)?.edited()
}

/// TextKit discards rendering attributes as it lays out edited fragments.
/// Only changes to the letters belong in the backing storage.
class DecoratedTextArea: DecoratedTextAreaBase {
  private var paintRecord: FieldPaint?
  private var spans: [ExactSceneFieldSpan] { paintRecord?.spans ?? [] }
  private var installed = false
  var composition: CFRunLoopObserver? { FieldPaintCompletion.observer(self) }
  private var appliedWire = ""
  private var paintedRevision: UInt64 = 0
  private var textChanged = false

  // UITextView reports the first character's font after a storage edit.
  private var fieldFont: UIFont?
  private var hasFonts = false
  override var font: UIFont? {
    get { hasFonts ? fieldFont : super.font }
    set {
      fieldFont = newValue
      super.font = newValue
      textChanged = true
    }
  }

  private func updateFonts() {
    let needed = spans.contains { $0.flags >= 256 }
    guard needed || hasFonts, let base = fieldFont ?? super.font else { return }
    fieldFont = base
    hasFonts = needed
    applyFieldFonts(textStorage, base, spans) { weight, slant in
      guard let host = self.textInputHost, let id = UInt32(exactly: self.tag) else { return nil }
      return decoratedFieldFont(host, id, base.pointSize, weight, slant)
    }
    if typingAttributes[.font] as? UIFont != base { typingAttributes[.font] = base }
  }

  override func insertText(_ text: String) {
    if hasFonts, markedTextRange == nil, let fieldFont {
      typingAttributes[.font] = fieldFont
    }
    super.insertText(text)
  }

  fileprivate func edited() {
    textChanged = true
    if !spans.isEmpty && markedTextRange != nil { applyDecorations() }
  }

  override var text: String! {
    didSet {
      textChanged = true
      applyDecorations()
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    placeBackgrounds()
    if !spans.isEmpty && markedTextRange != nil { applyDecorations() }
  }

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if paintRecord != nil, traitCollection.hasDifferentColorAppearance(comparedTo: previous) {
      setNeedsLayout()
    }
  }

  private func placeBackgrounds() {
    paintRecord?.place(
      in: layer, at: CGPoint(x: textContainerInset.left, y: textContainerInset.top)
    ) { $0.resolvedColor(with: traitCollection).cgColor }
  }

  override func textInputResetRecycled() {
    clearDecorations()
    updateFonts()
    fieldFont = nil
    super.textInputResetRecycled()
  }

  private func clearDecorations() {
    appliedWire = ""
    paintRecord?.clear()
    paintRecord = nil
  }

  func applyDecorations() {
    guard composition == nil, let layout = textLayoutManager,
      let host = textInputHost, let scene = host.snapshot, let id = UInt32(exactly: tag),
      host.views[id] === self
    else { return }
    let wire = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.fielddecorations.rawValue, UInt64(id), $0)
    }
    if markedTextRange != nil {
      guard !spans.isEmpty || !wire.isEmpty else { return }
      clearDecorations()
      FieldPaintCompletion.watch(
        self, marked: { $0.markedTextRange != nil }, repaint: { $0.applyDecorations() })
      return
    }
    defer { textChanged = false }
    let current = paintRecord?.current == true
    if !wire.isEmpty && (!current || scene.header.revision != paintedRevision) {
      guard textStorage.string.utf8.elementsEqual(scene.text(id).utf8) else {
        clearDecorations()
        updateFonts()
        return
      }
      paintedRevision = scene.header.revision
    }
    if wire == appliedWire && (current || wire.isEmpty) {
      guard textChanged || (hasFonts && spans.isEmpty) else { return }
      updateFonts()
      guard !spans.isEmpty else { return }
      layout.invalidateRenderingAttributes(for: layout.documentRange)
      paint(layout, in: nil)
      placeBackgrounds()
      return
    }
    clearDecorations()
    guard !wire.isEmpty else {
      updateFonts()
      return
    }
    var radii: [Int: CGFloat] = [:]
    guard let decoded = fieldSpans(wire, radius: { radii[$0] = $1 }) else {
      host.refuse("Invalid field decoration spans")
      return
    }
    appliedWire = wire
    paintRecord = FieldPaint(decoded, radii, textStorage, layout, controlColour)
    updateFonts()
    if !installed {
      installed = true
      let validate = layout.renderingAttributesValidator
      layout.renderingAttributesValidator = { [weak self] manager, fragment in
        validate?(manager, fragment)
        self?.paint(manager, in: fragment.rangeInElement)
      }
    }
    paint(layout, in: nil)
    placeBackgrounds()
  }

  private func paint(_ layout: NSTextLayoutManager, in fragment: NSTextRange?) {
    guard paintRecord?.current == true, markedTextRange == nil else { return }
    layout.paintField(spans, textStorage.length, fragment, controlColour)
  }
}
