// CSS's 3D transforms on both Apple platforms (LLP 1077 D8): `rotate` about
// an axis, `translate`'s z, a parent's `perspective` about its
// `perspective-origin`, and `backface-visibility`. Core Animation's layer
// transform is CSS's matrix (WebKit draws CSS 3D with it); its sublayers
// flatten into its plane, which is CSS's initial `transform-style: flat`.
import QuartzCore
#if os(iOS) || os(tvOS)
import UIKit
#else
import AppKit
#endif

extension NodeView {
    static let zeroAxis: [Double] = [0, 0, 0]

    @inline(__always)
    var isZeroRotationAxis: Bool {
        rotationAxis.count == 3 && rotationAxis[0] == 0 && rotationAxis[1] == 0 && rotationAxis[2] == 0
    }

    /// The node's transform in space when it has one — a rotation out of the
    /// screen's plane or a z translation — about `origin` (from the layer's
    /// anchor), else nil and the 2D path applies. `shift` is what a lifted
    /// Arrange row already moved by its frame (macOS).
    func spaceTransform(origin d: CGPoint, scale s: CGPoint, shift: CGPoint = .zero) -> CATransform3D? {
        let ax: CGFloat, ay: CGFloat, az: CGFloat
        if isZeroRotationAxis {
            if let nums = style["rotate_axis"]?.numbers {
                guard nums.count == 3 else { return nil }
                ax = nums[0]; ay = nums[1]; az = nums[2]
            } else {
                ax = 0; ay = 0; az = 1
            }
        } else {
            guard rotationAxis.count == 3 else { return nil }
            ax = rotationAxis[0]; ay = rotationAxis[1]; az = rotationAxis[2]
        }
        let z = number("translate_z")
        guard ax != 0 || ay != 0 || z != 0 else { return nil }
        var t = CATransform3DMakeTranslation(translate.x - shift.x + d.x, translate.y - shift.y + d.y, z)
        t = CATransform3DRotate(t, rotate * .pi / 180, ax, ay, az)
        t = CATransform3DScale(t, s.x, s.y, 1)
        return CATransform3DTranslate(t, -d.x, -d.y, 0)
    }

    /// Whether the box stands in space: turned out of the screen's plane or
    /// moved along z. Only such a box is drawn off its frame in a way the
    /// platform's own hit test cannot see.
    var standsInSpace: Bool {
        if isZeroRotationAxis {
            if let nums = style["rotate_axis"]?.numbers, nums.count == 3, (nums[0] != 0 || nums[1] != 0) {
                return true
            }
        } else if rotationAxis.count == 3, (rotationAxis[0] != 0 || rotationAxis[1] != 0) {
            return true
        }
        return number("translate_z") != 0
    }

    /// Where Core Animation draws the box, as a homography (row major, as
    /// `NodeView.map` takes it) from its bounds to its superview's
    /// coordinates: its layer's transform about its anchor point, then the
    /// holder's `sublayerTransform` (the parent's perspective) about the
    /// holder's anchor, each read from the layer as drawn. Nil where the
    /// platform's own geometry is already where the box is drawn: on iOS a
    /// box not in space (UIKit converts through a 2D transform); on macOS an
    /// untransformed box, and a child a canvas's surface places itself.
    var plane: [Double]? {
        #if os(iOS) || os(tvOS)
        let own: CALayer? = standsInSpace ? layer : nil
        #else
        // AppKit sees no layer transform at all: translate, rotate, scale, a
        // press, a layout transition's offset, and the 3D rows alike.
        let own = placement == nil && !placementHidden && !CATransform3DIsIdentity(layer?.transform ?? CATransform3DIdentity) ? layer : nil
        #endif
        // The superview's layer holds the perspective (`applyPerspective`);
        // AppKit attaches it as the superlayer only once the window draws,
        // and a superview with no layer (a root) holds none.
        guard let own, let sup = superview else { return nil }
        func anchor(_ l: CALayer) -> CATransform3D {
            let b = l.bounds
            return CATransform3DMakeTranslation(b.minX + b.width * l.anchorPoint.x, b.minY + b.height * l.anchorPoint.y, 0)
        }
        #if os(iOS) || os(tvOS)
        var m = CATransform3DConcat(CATransform3DInvert(anchor(own)), own.transform)
        let position = own.position
        #else
        // Where the anchor sits in the superview: on macOS from the frame,
        // AppKit's own geometry, since the layer's position is in its
        // superlayer's space, which is not the superview's until a layerless
        // superview's subtree is attached and flipped. When this view and its
        // superview have opposite vertical orientations, flip Y before the
        // layer transform and place the anchor from the opposite vertical edge.
        let flip = isFlipped != sup.isFlipped
        var m = CATransform3DInvert(anchor(own))
        if flip { m = CATransform3DConcat(m, CATransform3DMakeScale(1, -1, 1)) }
        m = CATransform3DConcat(m, own.transform)
        let py = flip ? frame.maxY - frame.height * own.anchorPoint.y : frame.minY + frame.height * own.anchorPoint.y
        let position = CGPoint(x: frame.minX + frame.width * own.anchorPoint.x, y: py)
        #endif
        m = CATransform3DConcat(m, CATransform3DMakeTranslation(position.x, position.y, 0))
        if let holder = superview?.layer, !CATransform3DIsIdentity(holder.sublayerTransform) {
            let a = anchor(holder)
            m = CATransform3DConcat(CATransform3DConcat(CATransform3DConcat(m, CATransform3DInvert(a)), holder.sublayerTransform), a)
        }
        // A point (x, y, 0, 1) times the row-vector matrix, z dropped.
        return [m.m11, m.m21, m.m41, m.m12, m.m22, m.m42, m.m14, m.m24, m.m44].map { Double($0) }
    }

    /// A point in the superview's coordinates on the box in space, in the
    /// box's own: the ray under the point meets the box's plane. Nil when
    /// the box takes no hit there, as CSS has it: the plane is behind the
    /// viewer, or its back face is toward them and `backface-visibility`
    /// hides it (which hides its subtree with it).
    func unproject(_ p: CGPoint, plane h: [Double]) -> CGPoint? {
        hidesBack(h) ? nil : NodeView.onPlane(p, h)
    }

    /// Whether the box's back face is toward the viewer and
    /// `backface-visibility: hidden` hides it: it is not drawn, so neither
    /// it nor anything in it takes a hit.
    func hidesBack(_ h: [Double]? = nil) -> Bool {
        guard style["backface_visibility"]?.string == "hidden", let h = h ?? plane else { return false }
        // The sign of the plane's orientation where it is in front of the
        // viewer (the map's Jacobian is det(h) / w³, and w > 0 there).
        let det = h[0] * (h[4] * h[8] - h[5] * h[7]) - h[1] * (h[3] * h[8] - h[5] * h[6]) + h[2] * (h[3] * h[7] - h[4] * h[6])
        #if os(macOS)
        if let sup = superview, isFlipped != sup.isFlipped { return det > 0 }
        #endif
        return det < 0
    }

    /// The point on the plane under `p`, or nil when that is behind the viewer.
    static func onPlane(_ p: CGPoint, _ h: [Double]) -> CGPoint? {
        guard let inv = NodeView.invert(h) else { return nil }
        let q = NodeView.map(inv, p)
        guard q.x.isFinite, q.y.isFinite, h[6] * q.x + h[7] * q.y + h[8] > 0 else { return nil }
        return q
    }

    /// The 3D rows (LLP 1077 D8) go on again when any of them changed.
    func applySpace(changedFrom old: NodeStyle) {
        if style.isEmpty && old.isEmpty { return }
        if style["rotate_axis"] != old["rotate_axis"]
            || style["translate_z"] != old["translate_z"]
            || style["perspective"] != old["perspective"]
            || style["perspective_origin"] != old["perspective_origin"]
            || style["backface_visibility"] != old["backface_visibility"] {
            applyTransform(); applyPerspective()
        }
    }

    /// `perspective` on the box that holds the children, about
    /// `perspective-origin`, and `backface-visibility` on the box itself.
    func applyPerspective() {
        #if os(iOS) || os(tvOS)
        let own: CALayer? = layer
        let holder: CALayer? = container.layer
        #else
        let own = layer
        let holder = container.layer
        #endif
        let hidden = style["backface_visibility"]?.string == "hidden"
        if own?.isDoubleSided == hidden { own?.isDoubleSided = !hidden }
        guard let holder else { return }
        let d = number("perspective")
        guard d > 0 else {
            // Its own children's holder, as the set below writes (never the
            // parent's, whose perspective is the parent's own).
            if !CATransform3DIsIdentity(holder.sublayerTransform) { holder.sublayerTransform = CATransform3DIdentity }
            return
        }
        // The vanishing point, from the holder's anchor.
        let axes = style["perspective_origin"]?.array ?? []
        func axis(_ i: Int, _ size: CGFloat) -> CGFloat {
            guard axes.count == 2 else { return size / 2 }
            if let points = axes[i].number { return points }
            if case .object(let o) = axes[i], let pct = o["pct"]?.number { return size * pct / 100 }
            return size / 2
        }
        let b = holder.bounds
        let anchor = CGPoint(x: b.minX + b.width * holder.anchorPoint.x, y: b.minY + b.height * holder.anchorPoint.y)
        let o = CGPoint(x: axis(0, bounds.width) - anchor.x, y: axis(1, bounds.height) - anchor.y)
        var p = CATransform3DIdentity
        p.m34 = -1 / d
        let t = CATransform3DConcat(CATransform3DConcat(CATransform3DMakeTranslation(-o.x, -o.y, 0), p), CATransform3DMakeTranslation(o.x, o.y, 0))
        if !CATransform3DEqualToTransform(holder.sublayerTransform, t) { holder.sublayerTransform = t }
    }
}

#if os(macOS)
// AppKit's geometry knows nothing of a layer's transform: its hit test and
// its conversions place every box at its frame. A transformed box — moved,
// turned, scaled, or in space — is drawn elsewhere, so these carry a point
// through each such box's plane, as the web's hit test does (LLP 1077 D8;
// Linux maps through the same plane).
extension NodeView {
    /// A hit-test point (in the superview's coordinates, AppKit's
    /// convention) moved to where AppKit's flat geometry finds what is drawn
    /// under it, when this box is transformed; nil when it takes no hit there.
    func spaceHit(_ point: NSPoint) -> NSPoint? {
        guard let h = plane, let sup = superview else { return point }
        return unproject(point, plane: h).map { convert($0, to: sup) }
    }

    /// `p` in `top`'s coordinates (the window's when nil) in this node's:
    /// AppKit's conversion, through the plane of each transformed box on the way.
    func descend(_ p: NSPoint, from top: NSView? = nil) -> NSPoint {
        var turned: [NodeView] = []
        var v: NSView? = self
        while let n = v, n !== top {
            if let node = n as? NodeView {
                if node !== self, let g = node.glassGeometry, g.a <= 0 || g.d <= 0 { return NSPoint(x: -1e9, y: -1e9) }
                if node.plane != nil { turned.append(node) }
            }
            v = n.superview
        }
        var p = p, at = top
        for node in turned.reversed() {
            guard let sup = node.superview, let h = node.plane else { continue }
            // Behind the viewer, the point is on no part of the box.
            p = NodeView.onPlane(sup.convert(p, from: at), h) ?? NSPoint(x: -1e9, y: -1e9)
            at = node
        }
        let local = convert(p, from: at)
        if let g = glassGeometry {
            guard g.a > 0, g.d > 0 else { return NSPoint(x: -1e9, y: -1e9) }
            return local.applying(g.inverted())
        }
        return local
    }

    /// `p` in this node's coordinates in `top`'s (the window's when nil):
    /// `descend` the other way.
    func ascend(_ p: NSPoint, to top: NSView?) -> NSPoint {
        var p = glassGeometry.map { p.applying($0) } ?? p, v: NSView = self
        while v !== top, let sup = v.superview {
            p = (v as? NodeView)?.plane.map { NodeView.map($0, p) } ?? v.convert(p, to: sup)
            v = sup
        }
        return v === top ? p : top?.convert(p, from: v) ?? v.convert(p, to: nil)
    }

    /// Whether this box has a non-identity layer plane without allocating its
    /// homography matrix (`plane`).
    private var hasPlane: Bool {
        superview != nil && placement == nil && !placementHidden && !CATransform3DIsIdentity(layer?.transform ?? CATransform3DIdentity)
    }

    /// Whether this node or one above it is drawn off its frame.
    var drawnOffFrame: Bool {
        var v: NSView? = self
        while let n = v {
            if let node = n as? NodeView, node.hasPlane || node.glassGeometry.map({ $0 != .identity }) == true { return true }
            v = n.superview
        }
        return false
    }
}
#endif

#if os(iOS) || os(tvOS)
package typealias SpaceView = UIView
#else
package typealias SpaceView = NSView
#endif

extension NodeView {
    /// `p` in this node's coordinates where it is drawn in `top`'s (the
    /// window's when nil): through each transformed box (UIKit's conversion
    /// carries them; AppKit's does not, so `ascend`), and through the
    /// placement of a child a canvas's surface placed (LLP 1014 D5), the
    /// canvas then carried out the same way — `local` the other way.
    func drawnPoint(_ p: CGPoint, in top: SpaceView? = nil) -> CGPoint {
        func out(_ v: NodeView, _ p: CGPoint, _ top: SpaceView?) -> CGPoint {
            #if os(iOS) || os(tvOS)
            return v.convert(p, to: top)
            #else
            return v.ascend(p, to: top)
            #endif
        }
        guard let placed = placedAncestor, let h = placed.placement, let canvas = placed.superview?.canvasOverlayOwner else {
            return out(self, p, top)
        }
        return canvas.drawnPoint(NodeView.map(h, out(self, p, placed)), in: top)
    }

    /// The bounds in `top`'s coordinates of `r` as drawn (`drawnPoint`).
    func drawnRect(_ r: CGRect, in top: SpaceView? = nil) -> CGRect {
        let corners = [CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.maxX, y: r.minY), CGPoint(x: r.maxX, y: r.maxY), CGPoint(x: r.minX, y: r.maxY)]
            .map { drawnPoint($0, in: top) }
        let xs = corners.map { $0.x }, ys = corners.map { $0.y }
        return CGRect(x: xs.min()!, y: ys.min()!, width: xs.max()! - xs.min()!, height: ys.max()! - ys.min()!)
    }

    /// Whether `drawnPoint` must carry a point through this box itself: a
    /// canvas places it, or (on macOS, whose conversion ignores layers) its
    /// layer is transformed.
    private var carriesDrawnPoints: Bool {
        #if os(iOS) || os(tvOS)
        placement != nil || placementHidden
        #else
        placement != nil || placementHidden || hasPlane || glassGeometry.map { $0 != .identity } == true
        #endif
    }

    /// Whether this view's own geometry transforms points off `parentOrigin + frame.origin`.
    private var transformsLocally: Bool {
        #if os(iOS) || os(tvOS)
        return carriesDrawnPoints || !transform.isIdentity || standsInSpace || !CATransform3DIsIdentity(layer.transform)
        #else
        return carriesDrawnPoints
        #endif
    }

    /// Layout supplies the untransformed overflow; the presenter adds boxes
    /// carried outside it by transforms, stopping at each clipping boundary
    /// and carrying any one-axis `clip` down its subtree on the clipped axis.
    package func documentOverflow(in document: SpaceView) -> CGRect {
        struct AxisClip {
            var x: (CGFloat, CGFloat)?
            var y: (CGFloat, CGFloat)?
            func apply(_ r: CGRect) -> CGRect? {
                let loX = x.map { max(r.minX, $0.0) } ?? r.minX
                let hiX = x.map { min(r.maxX, $0.1) } ?? r.maxX
                let loY = y.map { max(r.minY, $0.0) } ?? r.minY
                let hiY = y.map { min(r.maxY, $0.1) } ?? r.maxY
                guard hiX > loX, hiY > loY else { return nil }
                return CGRect(x: loX, y: loY, width: hiX - loX, height: hiY - loY)
            }
            func intersecting(x range: (CGFloat, CGFloat)) -> AxisClip? {
                let next = x.map { (max($0.0, range.0), min($0.1, range.1)) } ?? range
                guard next.1 > next.0 else { return nil }
                return AxisClip(x: next, y: y)
            }
            func intersecting(y range: (CGFloat, CGFloat)) -> AxisClip? {
                let next = y.map { (max($0.0, range.0), min($0.1, range.1)) } ?? range
                guard next.1 > next.0 else { return nil }
                return AxisClip(x: x, y: next)
            }
        }
        // The origin is already on the pixel grid. Snap the other edge from
        // its layout origin too, so a right-aligned root ends at the viewport.
        let extent = grid.map { place in
            let scale = CGFloat(place.origin.scale)
            return CGSize(width: PixelGrid.length(content.width, from: place.origin, vertical: false, scale: scale),
                          height: PixelGrid.length(content.height, from: place.origin, vertical: true, scale: scale))
        } ?? content
        var reach = scale.x == 0 || scale.y == 0 ? CGRect.null : drawnRect(CGRect(origin: .zero, size: extent), in: document)
        // A transform may extend the scroll area, but its original border
        // box still counts, even when one axis collapses.
        if let parent = superview {
            #if os(iOS) || os(tvOS)
            let original = CGRect(x: layer.position.x - bounds.width * layer.anchorPoint.x,
                                  y: layer.position.y - bounds.height * layer.anchorPoint.y,
                                  width: bounds.width, height: bounds.height)
            #else
            let original = frame
            #endif
            reach = reach.union(parent.convert(original, to: document))
        }
        // A canvas placement or a transform needs corner conversion; untransformed
        // direct children accumulate their document origin by frame offset without
        // walking the view hierarchy per node.
        #if os(iOS) || os(tvOS)
        let rootCarried = placedAncestor != nil || transformsLocally
        let matchFlip = true
        #else
        let rootCarried = placedAncestor != nil || drawnOffFrame
        let matchFlip = document.isFlipped
        #endif
        let rootOrigin: CGPoint? = !rootCarried ? translationOrigin(in: document) : nil
        var below: [(NodeView, Bool, AxisClip?, CGPoint?)] = [(self, rootCarried, nil, rootOrigin)]
        while let (child, carried, clip, knownOrigin) = below.popLast() {
            guard child.style["display"]?.string != "none", child.props["semanticTag"] != "dialog",
                  child.props["popover"] == nil else { continue }
            guard child.scale.x != 0, child.scale.y != 0 else { continue }
            if child.bounds.width > 0, child.bounds.height > 0 {
                let raw: CGRect
                if carried {
                    raw = child.drawnRect(child.bounds, in: document)
                } else if let origin = knownOrigin {
                    raw = CGRect(origin: origin, size: child.bounds.size)
                } else {
                    raw = child.convert(child.bounds, to: document)
                }
                if raw.origin.x.isFinite, raw.origin.y.isFinite, raw.width.isFinite, raw.height.isFinite,
                   let box = clip == nil ? raw : clip!.apply(raw) {
                    reach = reach.union(box)
                }
            }
            #if canImport(UIKit)
            let scrolls = child.scrollView != nil
            #else
            let scrolls = child.scroll != nil
            #endif
            guard !scrolls else { continue }
            let childClip: AxisClip?
            if !child.overflowClips {
                childClip = clip
            } else if child.clipsOneAxis {
                let pad = carried ? child.drawnRect(child.overflowPaddingBox, in: document) : child.convert(child.overflowPaddingBox, to: document)
                guard pad.origin.x.isFinite, pad.origin.y.isFinite, pad.width.isFinite, pad.height.isFinite else { continue }
                let base = clip ?? AxisClip()
                let clipped = child.style["overflow_x"]?.string == "clip"
                    ? base.intersecting(x: (pad.minX, pad.maxX))
                    : base.intersecting(y: (pad.minY, pad.maxY))
                guard let clipped else { continue }
                childClip = clipped
            } else {
                continue
            }
            #if canImport(UIKit)
            if let flat = presenter?.flats.documentOverflow(of: child, in: document),
               let box = childClip == nil ? flat : childClip!.apply(flat) {
                reach = reach.union(box)
            }
            #endif
            let fastOrigin: CGPoint? = (!carried && child.container === child && child.semanticTag != "tr") ? knownOrigin : nil
            for next in child.childNodes {
                let nextCarried = carried || next.transformsLocally
                let nextOrigin: CGPoint?
                if !nextCarried, let base = fastOrigin, Self.isTranslationStep(next, matchingFlip: matchFlip) {
                    nextOrigin = CGPoint(x: base.x + next.frame.origin.x, y: base.y + next.frame.origin.y)
                } else {
                    nextOrigin = nil
                }
                below.append((next, nextCarried, childClip, nextOrigin))
            }
        }
        return reach
    }

    /// Whether `view` maps coordinates into its superview purely by translating
    /// by `frame.origin` (unit scale, zero rotation, zero bounds origin, no
    /// layer or sublayer transform, and matching `isFlipped` on macOS).
    private static func isTranslationStep(_ view: PlatformView, matchingFlip: Bool) -> Bool {
        guard view.bounds.origin == .zero, view.bounds.size == view.frame.size else { return false }
        #if os(macOS)
        guard view.isFlipped == matchingFlip, view.frameRotation == 0, view.boundsRotation == 0 else { return false }
        if let layer = view.layer, !CATransform3DIsIdentity(layer.transform) || !CATransform3DIsIdentity(layer.sublayerTransform) { return false }
        #else
        guard view.transform == .identity,
              CATransform3DIsIdentity(view.layer.transform),
              CATransform3DIsIdentity(view.layer.sublayerTransform) else { return false }
        #endif
        return true
    }

    /// Exact origin of `self` in `document` when every view from `self` up to
    /// `document` is translation-only; nil if any ancestor scales, rotates,
    /// flips, offsets its bounds origin, or transforms its layers.
    private func translationOrigin(in document: PlatformView) -> CGPoint? {
        #if os(macOS)
        let matchFlip = document.isFlipped
        guard document.bounds.origin == .zero, document.bounds.size == document.frame.size,
              document.boundsRotation == 0 else { return nil }
        if let layer = document.layer, !CATransform3DIsIdentity(layer.sublayerTransform) { return nil }
        #else
        let matchFlip = true
        guard document.bounds.origin == .zero, CATransform3DIsIdentity(document.layer.sublayerTransform) else { return nil }
        #endif
        var x: CGFloat = 0, y: CGFloat = 0
        var cur: PlatformView = self
        while cur !== document {
            guard Self.isTranslationStep(cur, matchingFlip: matchFlip), let up = cur.superview else { return nil }
            x += cur.frame.origin.x
            y += cur.frame.origin.y
            cur = up
        }
        return CGPoint(x: x, y: y)
    }
}
