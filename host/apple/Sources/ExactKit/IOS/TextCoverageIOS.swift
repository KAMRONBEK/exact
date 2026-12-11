// Single-color text keeps shape and profiled color separate on UIKit.
#if os(iOS) || os(tvOS)
import UIKit

final class TextCoverage {
    let mask: CGImage
    let color: CGColor
    let drawing: TextDrawing?
    var bytes: Int { mask.bytesPerRow * mask.height }

    convenience init(_ mask: CGImage, color: CGColor) {
        self.init(mask, color: color, drawing: nil)
    }

    fileprivate convenience init(_ mask: CGImage, drawing: TextDrawing) {
        self.init(mask, color: drawing.color, drawing: drawing)
    }

    private init(_ mask: CGImage, color: CGColor, drawing: TextDrawing?) {
        self.mask = mask
        self.drawing = drawing
        // Keep each paint operation's opacity in coverage, including overlapping glyphs
        self.color = color.copy(alpha: 1) ?? color
    }

    /// Rebind a mask only after proving that its paint operations and opacity match the new glyph plan.
    func reusing(for drawing: TextDrawing) -> TextCoverage? {
        guard let previous = self.drawing, drawing.sharesCoverage(with: previous) else { return nil }
        return previous === drawing ? self : TextCoverage(mask, drawing: drawing)
    }

    /// Materializes profiled colored pixels for paths where Core Animation cannot combine
    /// `backgroundColor` + `mask` (CSS `text-shadow`, numeral roll `CATransition`, or an inline
    /// context-menu cutout mask).
    func painted() -> CGImage? {
        let space = CGColorSpace(name: CGColorSpace.extendedLinearSRGB)!
        guard let context = CGContext(data: nil, width: mask.width, height: mask.height, bitsPerComponent: 16,
            bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue |
                CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder16Little.rawValue) else { return nil }
        let bounds = CGRect(x: 0, y: 0, width: mask.width, height: mask.height)
        context.clip(to: bounds, mask: mask)
        context.setFillColor(color)
        context.fill(bounds)
        return context.makeImage()
    }
}

extension TextDrawing {
    /// Profile-only changes keep coverage when glyph paint, placement and opacity are unchanged.
    func sharesCoverage(with other: TextDrawing) -> Bool {
        guard frame == other.frame, scale == other.scale, pixelWidth == other.pixelWidth, pixelHeight == other.pixelHeight,
              smooths == other.smooths, color.alpha == other.color.alpha, positions == other.positions,
              lines.count == other.lines.count else { return false }
        return zip(lines, other.lines).allSatisfy { left, right in
            left.runs.count == right.runs.count && zip(left.runs, right.runs).allSatisfy { a, b in
                CFEqual(a.font, b.font) && a.glyphs == b.glyphs && a.positions == b.positions
            }
        }
    }

    /// Generate the displayed mask without retaining its pixels in the glyph-value cache.
    func coverage() -> TextCoverage? {
        guard pixelWidth > 0, pixelHeight > 0, pixelWidth < Int.max - 63 else { return nil }
        let width = pixelWidth, height = pixelHeight, row = (pixelWidth + 63) & ~63
        let (bytes, overflow) = row.multipliedReportingOverflow(by: height)
        guard !overflow else { return nil }
        return withScratch(bytes) { data in
            guard let context = CGContext(data: data, width: width, height: height, bitsPerComponent: 8,
                bytesPerRow: row, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue) else { return nil }
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: scale, y: -scale)
            paint(context)
            guard let image = context.makeImage() else { return nil }
            return TextCoverage(image, drawing: self)
        }
    }
}

extension TextRasterJob {
    /// Workers finish the mask before closing their mailbox; urgent publication can still reuse a live mask first.
    func renderPrepared(node: UInt32) -> TextRasterImage? {
        let rendered = renderDiagnosed(node: node)
        guard let result = rendered, case .drawn(let drawing) = result.content else { return rendered }
        let paint = TextRenderMetrics.shared.begin()
        let coverage = drawing.coverage()
        TextRenderMetrics.shared.end(paint, kind: .coveragePaint, node: node,
            width: drawing.pixelWidth, height: drawing.pixelHeight, bytes: coverage?.bytes ?? 0)
        return coverage.map { result.replacingInk(with: .coverage($0)) } ?? result
    }
}

/// Mask child of `CoverageLayer` with implicit Core Animation actions disabled.
private final class CoverageMaskLayer: CALayer {
    override func action(forKey event: String) -> (any CAAction)? { nil }
}

/// Bare Core Animation layer displaying single-color text coverage with no child `UIView`.
/// Uses `backgroundColor` + an 8-bit alpha `mask` layer so one 1-byte/pixel mask serves any
/// profiled `CGColor` (sRGB, Display P3, Adobe RGB, extended). Falls back to maskless `contents`
/// pixels only when Core Animation needs the layer's own alpha without a mask (a CSS `text-shadow`,
/// a numeral roll `CATransition`, or an inline context-menu `hideRun` cutout).
final class CoverageLayer: InkLayer {
    private(set) var coverage: TextCoverage?
    private var appliedColor: CGColor?
    private var shownMask: CGImage?
    private var shownScale: CGFloat = 0
    private var maskLayer: CoverageMaskLayer?
    /// True while showing painted pixels in `contents` instead of `backgroundColor` + `mask`.
    private(set) var usesPaintedContents = false
    private var wantsPainted = false
    /// Set while `ContextMenuHost.hideRun` owns `mask` with an even-odd cutout.
    private(set) var hasExternalMask = false
    var drawing: TextDrawing? { coverage?.drawing }
    /// Set while a row parks inside a batch: cleared if the layer is not repainted by batch end.
    var needsDeferredClear = false
    var hasDisplayedCoverage: Bool {
        coverage != nil && (usesPaintedContents ? contents != nil : shownMask != nil)
    }

    override var bounds: CGRect {
        didSet {
            if !hasExternalMask, let m = maskLayer, m.frame != bounds {
                m.frame = bounds
            }
        }
    }

    func show(_ coverage: TextCoverage, scale: CGFloat, painted: Bool = false) {
        needsDeferredClear = false
        wantsPainted = painted
        let usePainted = painted || hasExternalMask
        let colorChanged = appliedColor.map { !CFEqual($0, coverage.color) } ?? true
        let maskChanged = shownMask !== coverage.mask || shownScale != scale
        self.coverage = coverage
        if usePainted {
            if !usesPaintedContents || colorChanged || maskChanged || contents == nil {
                if !hasExternalMask && mask != nil { mask = nil }
                if backgroundColor != nil { backgroundColor = nil }
                appliedColor = coverage.color
                shownMask = coverage.mask
                shownScale = scale
                usesPaintedContents = true
                if contentsScale != scale { contentsScale = scale }
                contents = coverage.painted()
            }
            return
        }
        if usesPaintedContents {
            if contents != nil { contents = nil }
            usesPaintedContents = false
        }
        if colorChanged || backgroundColor == nil {
            appliedColor = coverage.color
            backgroundColor = coverage.color
        }
        let m = maskLayer ?? {
            let made = CoverageMaskLayer()
            made.contentsGravity = .resize
            maskLayer = made
            return made
        }()
        if m.frame != bounds { m.frame = bounds }
        if maskChanged || (m.contents as AnyObject?) !== coverage.mask {
            shownMask = coverage.mask
            shownScale = scale
            if m.contentsScale != scale { m.contentsScale = scale }
            m.contents = coverage.mask
        }
        if mask !== m { mask = m }
    }

    /// Installs an external cutout mask (used by `ContextMenuHost.hideRun`), materializing
    /// colored pixels into `contents` so the external mask does not replace the glyph mask.
    func installExternalMask(_ externalMask: CALayer) {
        if !usesPaintedContents, let coverage {
            backgroundColor = nil
            contentsScale = shownScale > 0 ? shownScale : contentsScale
            contents = coverage.painted()
            usesPaintedContents = true
        }
        hasExternalMask = true
        mask = externalMask
    }

    /// Removes the external cutout mask installed by `installExternalMask` and restores
    /// 8-bit `backgroundColor` + `mask` rendering unless painted pixels are still required.
    func clearExternalMask() {
        guard hasExternalMask else { return }
        hasExternalMask = false
        mask = nil
        if !wantsPainted, let coverage {
            let scale = shownScale > 0 ? shownScale : contentsScale
            show(coverage, scale: scale, painted: false)
        }
    }

    func clear() {
        needsDeferredClear = false
        hasExternalMask = false
        wantsPainted = false
        usesPaintedContents = false
        if contents != nil { contents = nil }
        if backgroundColor != nil { backgroundColor = nil }
        if mask != nil { mask = nil }
        if maskLayer?.contents != nil { maskLayer?.contents = nil }
        appliedColor = nil
        shownMask = nil
        shownScale = 0
        coverage = nil
    }
}

/// A UIKit hierarchy for the text's box, the layer that clips its ink and
/// cast while UIKit resizes the box, and the layer inside it that holds them.
final class TextBoxView: UIView {
    private final class LinesView: UIView {
        override class var layerClass: AnyClass { InkLayer.self }
    }
    override class var layerClass: AnyClass { TextBoxLayer.self }
    let lines: UIView = LinesView(frame: .zero)
    /// The ink and cast's layer, where a fade between two of their pictures
    /// runs inside the clip (`TextBoxLayer.showNewPixels`). It has no size: its
    /// sublayers keep the lines' coordinates, and a transition draws them all.
    let inks = InkLayer()
    var box: TextBoxLayer { layer as! TextBoxLayer }

    init() {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        lines.isUserInteractionEnabled = false
        addSubview(lines)
        lines.layer.addSublayer(inks)
        box.lines = lines.layer
        box.inks = inks
        box.anchorPoint = .zero
        lines.layer.anchorPoint = .zero
        inks.anchorPoint = .zero
    }

    required init?(coder: NSCoder) { nil }
}
#endif
