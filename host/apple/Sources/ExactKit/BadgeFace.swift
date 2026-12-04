#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// A bar item's face drawn from a button whose one child is a filled box
/// holding a text, a symbol or a picture (an avatar, a badge): CSS's colours and
/// corners at the bar's image size, light and dark, as the platform draws an image that retains its colours.
package struct BadgeFace: Equatable {
    /// A bar item's image size; a title's avatar takes the author's.
    package static let size: CGFloat = 36
    package let size: CGFloat
    let text: String, symbol: String?
    /// The box's picture (an avatar's photo) once it has loaded, and how it
    /// fills the box (`object-fit`). Until then the face is the box's fill,
    /// with its text or symbol if it has one.
    let picture: CGImage?, natural: CGSize, fit: String
    /// The picture's node, loaded or not.
    package let pictureNode: UInt32?
    let light: [[Double]], dark: [[Double]]
    let corners: [CGSize]
    /// The face's outline in `rect`, its box's corners
    package func outline(in rect: CGRect) -> CGPath { BorderPaint.roundedRect(rect, corners, shape: nil) }
    #if !os(macOS)
    private let darkScheme: Bool
    private let textSize: CGFloat
    private let textWeight: Int
    /// The fill's and the ink's share of the tint where each is the tint (`AccentColor` 1,
    /// `Highlight` 0.2), nil otherwise.
    private let shares: [Double?]
    /// The fill's and the ink's own tint in a bar: where each is the tint, the `accent-color` written
    /// at or above it below `barOwner`. Nil for a part that is the bar's tint, or no tint.
    private let accents: [UIColor?]
    #endif
    package init?(_ button: NodeView) {
        // A child hidden as authored is no part of the face.
        let kids = button.childNodes.filter { $0.style["display"]?.string != "none" }
        guard kids.count == 1, let box = kids.first else { return nil }
        self.init(box: box)
    }
    /// The face of a filled box holding a text, a symbol or a picture (a title's
    /// avatar, §9.10, too). `authored`: draw it at the size the author gave
    /// the box (`faceBoxSize`, the authored points a replaced header has no frame for), between 20
    /// and 44, as a title's avatar is; otherwise at a bar item's 36. `barOwner`: for a face drawn in
    /// its view's tint (`image(dimmed:in:)`), the node at and above which an `accent-color` is the
    /// bar's own tint, not the face's (a title's route).
    package init?(box: NodeView, authored: Bool = false, barOwner: NodeView? = nil) {
        guard box.channels("background_color") != nil else { return nil }
        var text = "", symbol: String?, ink: NodeView?, pictured: NodeView?
        // Shown parts only: a part hidden as authored, or one `visibility`
        // hides (a paragraph keeps a run that computes `visible`), is not drawn.
        func walk(_ node: NodeView) {
            for child in node.childNodes where child.style["display"]?.string != "none"
                && !(child.isParagraph ? !child.accessibilityExposed : child.kind == "image" && child.cssVisibilityHidden) {
                if child.kind == "image", let name = child.faceSymbol { symbol = symbol ?? name; ink = ink ?? child }
                else if child.kind == "image", child.imageSource != nil { pictured = pictured ?? child }
                else if child.isParagraph, text.isEmpty { text = child.drawnContent; ink = ink ?? child }
                else { walk(child) }
            }
        }
        walk(box)
        guard !text.isEmpty || symbol != nil || pictured != nil else { return nil }
        let key = "text_color"
        func colours(_ dark: Bool) -> [[Double]] {
            [box.carriedChannels("background_color", dark: dark) ?? [0, 0, 0, 0], ink?.carriedChannels(key, dark: dark) ?? (dark ? [1, 1, 1, 1] : [0, 0, 0, 1])]
        }
        let given = authored ? box.props["faceBoxSize"].flatMap { s -> CGFloat? in
            let parts = s.split(separator: "x").compactMap { Double($0) }
            return parts.count == 2 ? CGFloat(min(parts[0], parts[1])) : nil
        } : nil
        size = min(max(given ?? Self.size, 20), 44)
        self.text = text; self.symbol = symbol
        pictureNode = pictured?.id
        picture = pictured?.raster?.image.image
        natural = pictured?.raster?.image.naturalSize ?? .zero
        fit = pictured?.style["object_fit"]?.string ?? "fill"
        light = colours(false); dark = colours(true)
        corners = box.cornerSizes(in: CGRect(x: 0, y: 0, width: size, height: size))
        #if !os(macOS)
        darkScheme = box.drawsDark
        let textNode = !authored && ink?.isParagraph == true ? ink : nil
        func writtenNumber(_ row: String) -> Double? {
            guard let textNode, textNode.wrote(row) else { return nil }
            return textNode.style[row]?.number
        }
        textSize = writtenNumber("font_size").map { CGFloat($0) } ?? size * 0.42
        textWeight = writtenNumber("font_weight").map(Int.init) ?? 500
        let shares = [box.style["background_color"]?.tintAlpha, ink?.style[key]?.tintAlpha]
        self.shares = shares
        accents = barOwner.map { owner in
            [shares[0] == nil ? nil : box.accent(below: owner), shares[1] == nil ? nil : ink?.accent(below: owner)]
        } ?? [nil, nil]
        #endif
    }
    // Joined by hand: interpolating an array goes through reflection, and
    // every batch builds each route's source.
    package var source: String {
        let rgba = { (c: [[Double]]) in c.map { $0.map { String($0) }.joined(separator: ",") }.joined(separator: ";") }
        var source = "\(text)|\(symbol ?? "")|\(pictureNode.map(String.init) ?? "")|\(picture.map { "\(ObjectIdentifier($0))" } ?? "")|\(fit)|\(rgba(light))|\(rgba(dark))|\(corners.map { "\($0.width)x\($0.height)" }.joined(separator: ","))|\(size)"
        #if !os(macOS)
        source += "|\(darkScheme)|\(textSize)|\(textWeight)|\(shares.map { $0.map { String($0) } ?? "" }.joined(separator: ","))"
        source += "|\(accents.map { $0.map { "\(ObjectIdentifier($0))" } ?? "" }.joined(separator: ","))"
        #endif
        return source
    }

    #if os(macOS)
    package var image: NSImage {
        NSImage(size: CGSize(width: size, height: size), flipped: true) { rect in
            let dark = NSAppearance.current.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            let colours = dark ? self.dark : self.light
            guard let context = NSGraphicsContext.current?.cgContext else { return false }
            context.addPath(BorderPaint.roundedRect(rect, self.corners, shape: nil))
            context.setFillColor(TextEngine.color(colours[0]).cgColor)
            context.fillPath()
            if let picture = self.picture {
                context.addPath(BorderPaint.roundedRect(rect, self.corners, shape: nil))
                context.clip()
                NSImage(cgImage: picture, size: self.natural).draw(in: RasterGeometry.rect(natural: self.natural, content: rect, fit: self.fit),
                                                                  from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
                return true
            }
            let ink = TextEngine.color(colours[1])
            // A palette colours a symbol; a path's template image is drawn through in the ink.
            if let symbol = self.symbol, let glyph = FaceSymbol.image(symbol, points: self.size * 0.42).flatMap({
                FaceSymbol.isOriginal(symbol) ? $0 : FaceSymbol.isCustom(symbol) ? FaceSymbol.tinted($0, ink) : $0.withSymbolConfiguration(NSImage.SymbolConfiguration(paletteColors: [ink]))
            }) {
                glyph.draw(in: CGRect(x: (rect.width - glyph.size.width) / 2, y: (rect.height - glyph.size.height) / 2, width: glyph.size.width, height: glyph.size.height))
            } else {
                let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: self.size * 0.42, weight: .medium), .foregroundColor: ink]
                let fit = (self.text as NSString).size(withAttributes: attrs)
                (self.text as NSString).draw(at: CGPoint(x: (rect.width - fit.width) / 2, y: (rect.height - fit.height) / 2), withAttributes: attrs)
            }
            return true
        }
    }
    #else
    package var image: UIImage { image(dimmed: false) }
    /// The face drawn; `dimmed`, its tint parts in the grey UIKit dims a tint to, which an original
    /// bitmap does not follow. `view`: the view that shows a face made with its `barOwner`, whose
    /// tint parts are then drawn as UIKit resolves a tint in that view (a label's
    /// `UIColor.tintColor` there): the view's own tint, or the part's accent, in the view's traits.
    package func image(dimmed: Bool, in view: UIView? = nil) -> UIImage {
        draw(darkScheme ? dark : light, dimmed: dimmed, in: view).withRenderingMode(.alwaysOriginal)
    }
    /// The face drawn again once its view's tint or traits have changed, or UIKit has dimmed the
    /// tint or returned it; nil for a face with no tint part, which looks the same either way.
    package func redrawn(dimmed: Bool, in view: UIView? = nil) -> UIImage? {
        shares.contains { $0 != nil } ? image(dimmed: dimmed, in: view) : nil
    }
    private func draw(_ c: [[Double]], dimmed: Bool, in view: UIView?) -> UIImage {
        let rect = CGRect(x: 0, y: 0, width: size, height: size)
        let colour = { (i: Int) -> UIColor in
            if let view, let share = shares[i] {
                // UIKit has already dimmed the tint the view reports, not an accent of the part's own.
                guard let own = accents[i]?.resolvedColor(with: view.traitCollection) else {
                    let tint = view.tintColor.resolvedColor(with: view.traitCollection)
                    return share < 1 ? tint.withAlphaComponent(share) : tint
                }
                return dimmed ? own.dimmedTint(share: share) : share < 1 ? own.withAlphaComponent(share) : own
            }
            let color = TextEngine.color(c[i])
            guard dimmed, let share = shares[i] else { return color }
            return color.dimmedTint(share: share)
        }
        return UIGraphicsImageRenderer(size: rect.size).image { _ in
            let shape = UIBezierPath(cgPath: BorderPaint.roundedRect(rect, corners, shape: nil))
            colour(0).setFill()
            shape.fill()
            if let picture {
                shape.addClip()
                UIImage(cgImage: picture).draw(in: RasterGeometry.rect(natural: natural, content: rect, fit: fit))
                return
            }
            let ink = colour(1)
            if let symbol, let source = FaceSymbol.image(symbol, points: size * 0.42, configuration: UIImage.SymbolConfiguration(pointSize: size * 0.42)) {
                let glyph = FaceSymbol.isOriginal(symbol) ? source : source.withTintColor(ink, renderingMode: .alwaysOriginal)
                glyph.draw(at: CGPoint(x: (rect.width - glyph.size.width) / 2, y: (rect.height - glyph.size.height) / 2))
            } else {
                shape.addClip()
                let font = TextEngine.cssWeight(textWeight, size: textSize) {
                    UIFont.systemFont(ofSize: textSize, weight: TextEngine.namedWeight($0))
                }
                let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: ink]
                let s = (text as NSString).size(withAttributes: attrs)
                (text as NSString).draw(at: CGPoint(x: (rect.width - s.width) / 2, y: (rect.height - s.height) / 2), withAttributes: attrs)
            }
        }
    }
    #endif

}

#if !os(macOS)
extension UIColor {
    /// The grey UIKit dims this tint to behind a modal (`tintAdjustmentMode = .dimmed`), at a tint
    /// role's `share` of it (`Highlight` 0.2). UIKit chooses it, including for a node's own accent.
    package func dimmedTint(share: Double) -> UIColor {
        let probe = UIView(); probe.tintColor = self; probe.tintAdjustmentMode = .dimmed
        return share < 1 ? probe.tintColor.withAlphaComponent(share) : probe.tintColor
    }
}
#endif
