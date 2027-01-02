#if canImport(UIKit)
  import UIKit

  // UITextView draws its letters in a subview, above its own draw(_:).
  private final class ReaderStrikes: UIView {
    override func draw(_ rect: CGRect) {
      (superview as? SelectableParagraph)?.drawLines(rect, strikes: true)
    }
  }

  @MainActor func redrawUnderline(_ reader: SelectableParagraph) {
    reader.setNeedsDisplay()
    let old = reader.subviews.first { $0 is ReaderStrikes }
    guard hasOffset(reader.textStorage, strikes: true) else {
      old?.removeFromSuperview()
      return
    }
    let front = old ?? ReaderStrikes(frame: CGRect(origin: .zero, size: reader.bounds.size))
    if old == nil {
      front.isOpaque = false
      front.isUserInteractionEnabled = false
      front.contentMode = .redraw
      front.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      reader.addSubview(front)
    }
    front.setNeedsDisplay()
  }

  extension SelectableParagraph {
    override func draw(_ rect: CGRect) {
      drawLines(rect, strikes: false)
      super.draw(rect)
    }

    fileprivate func drawLines(_ rect: CGRect, strikes: Bool) {
      guard let layout = textLayoutManager, let ctx = UIGraphicsGetCurrentContext() else { return }
      let origin = CGPoint(x: textContainerInset.left, y: textContainerInset.top)
      traitCollection.performAsCurrent { underlineReader(layout, ctx, origin, rect, strikes) }
    }
  }
#else
  import AppKit
  extension MacParagraph {
    override func draw(_ rect: CGRect) {
      func drawLines(_ strikes: Bool) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        if let layout = textLayoutManager {
          underlineReader(layout, ctx, textContainerOrigin, rect, strikes)
        } else if let layout = layoutManager, let container = textContainer {
          drawOffsetLines(
            layout, layout.glyphRange(for: container), textContainerOrigin, ctx, strikes)
        }
      }
      drawLines(false)
      super.draw(rect)
      if let textStorage, hasOffset(textStorage, strikes: true) { drawLines(true) }
    }
  }
#endif

@MainActor private func underlineReader(
  _ layout: NSTextLayoutManager, _ ctx: CGContext, _ origin: CGPoint, _ dirtyRect: CGRect,
  _ strikes: Bool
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
      readerDecoration(text, box, box.minY + line.glyphOrigin.y, mode, ctx, strikes)
    }
    return true
  }
}
