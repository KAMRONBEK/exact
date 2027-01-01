#if canImport(UIKit)
  import UIKit
  // TextKit invalidates its own canvas. The underline belongs to the containing view.
  @MainActor func redrawUnderline(_ reader: SelectableParagraph) { reader.setNeedsDisplay() }

  extension SelectableParagraph {
    override func draw(_ rect: CGRect) {
      defer { super.draw(rect) }
      guard let layout = textLayoutManager, let ctx = UIGraphicsGetCurrentContext() else { return }
      let origin = CGPoint(x: textContainerInset.left, y: textContainerInset.top)
      traitCollection.performAsCurrent { underlineReader(layout, ctx, origin, rect) }
    }
  }
#else
  import AppKit
  extension MacParagraph {
    override func draw(_ rect: CGRect) {
      defer { super.draw(rect) }
      guard let ctx = NSGraphicsContext.current?.cgContext else { return }
      if let layout = textLayoutManager {
        underlineReader(layout, ctx, textContainerOrigin, rect)
      } else if let layout = layoutManager, let container = textContainer {
        drawOffsetLines(layout, layout.glyphRange(for: container), textContainerOrigin, ctx)
      }
    }
  }
#endif

@MainActor private func underlineReader(
  _ layout: NSTextLayoutManager, _ ctx: CGContext, _ origin: CGPoint, _ dirtyRect: CGRect
) {
  ctx.saveGState()
  defer { ctx.restoreGState() }
  ctx.translateBy(x: origin.x, y: origin.y)
  ctx.scaleBy(x: 1, y: -1)
  layout.enumerateTextLayoutFragments(from: nil, options: []) { fragment in
    let frame = fragment.layoutFragmentFrame
    if frame.minY + origin.y > dirtyRect.maxY { return false }
    if frame.maxY + origin.y < dirtyRect.minY { return true }
    for line in fragment.textLineFragments {
      let text = line.attributedString.attributedSubstring(from: line.characterRange)
      let box = line.typographicBounds.offsetBy(dx: frame.minX, dy: frame.minY)
      let mode = layout.textContainer?.lineBreakMode ?? .byWordWrapping
      readerUnderline(text, box, box.minY + line.glyphOrigin.y, mode, ctx)
    }
    return true
  }
}
