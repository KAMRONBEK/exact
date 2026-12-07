// A page with no native container drawn past its area (LLP 1130 D1) and D13 scroller reach
// (LLP 1123 D13): the document scrolls under the status bar and home indicator, and each
// scroller reaches past its box by the kernel's `ScrollTerms.reach`.
#if os(iOS) || os(tvOS)
import UIKit

extension UIScrollView {
    /// The content point at the top-left of what the page lays out under:
    /// the scroll, and for a page drawn past its area its margins. A content
    /// point less it is a point of the kernel's viewport (a box, `clientX`);
    /// a viewport point plus it is a content point.
    package var pageOrigin: CGPoint {
        let m = (self as? Viewport)?.pageMargins ?? .zero
        return CGPoint(x: contentOffset.x + m.left, y: contentOffset.y + m.top)
    }
    /// What the page lays out under, in content coordinates: the bounds less
    /// those margins, where something is shown clear of the status bar and
    /// the home indicator.
    package var pageBounds: CGRect { bounds.inset(by: (self as? Viewport)?.pageMargins ?? .zero) }
    /// Its size.
    package var pageSize: CGSize { pageBounds.size }
}

extension Presenter {
    /// The bands past the page's area the viewport takes for a page with no
    /// container (D1): the status bar's and the home indicator's, and the
    /// sides' in landscape. The document sits inside them and its content is
    /// that much larger, so its offsets are the area's. Zero where the
    /// viewport is the area (a container, `viewport-fit=cover`, tvOS, the
    /// agent's explicit size).
    package var pageMargins: UIEdgeInsets {
        get { (viewport as? Viewport)?.pageMargins ?? .zero }
        set { (viewport as? Viewport)?.pageMargins = newValue }
    }
    /// The page's area in the viewport's superview, against which the
    /// keyboard's overlap is measured.
    package var pageFrame: CGRect { viewport.frame.inset(by: pageMargins) }

    /// Registers each route's top/bottom edge scrollers from the kernel's solve (`OwnerBlocks.edgeScrollers`,
    /// LLP 1123 rule 4) and syncs D12 authored `edge-effect` bar interactions (`ControlBars.sync`).
    package func reachPageEdges() {
        #if os(iOS)
        for c in navigation.routeSurfaces.values {
            let registered = owners.edgeScrollers[c.node.id]
            c.registerEdges(top: registered?.top.flatMap { views[$0] }, bottom: registered?.bottom.flatMap { views[$0] })
        }
        #endif
        ControlBars.sync(in: self)
    }
}

extension NodeView {
    /// The vertical scroller at this box's top, itself or through boxes each at their parent's top (this box's content
    /// box, a deeper box's bounds), as layout put them.
    package func scrollerAtTop(root: Bool = true) -> NodeView? {
        if scrollsVertically, scrollView != nil { return self }
        let top = root ? contentBox().minY : bounds.minY
        for case let child as NodeView in container.subviews where !child.isHidden
            && convert(ControlBars.laid(child), from: child.superview).minY <= top + 0.5 {
            if let found = child.scrollerAtTop(root: false) { return found }
        }
        return nil
    }

    /// Reach (LLP 1123 D13): the scroll view's frame grows past the box by `reach` on each edge,
    /// as the kernel's terms give it, keeping CSS `scrollTop` and `scrollLeft` unclamped. D14's
    /// writer, called next, measures every term from the reached frame, writes the insets that put
    /// the content back where layout put it, and clamps the offset to the range they make; so its
    /// reach is applied first and the writer after it (`NodeView.writeTerms`), as reach grows
    /// and as it shrinks.
    package func setReach(_ reach: UIEdgeInsets, settleGrouped: Bool = true) {
        guard scrollView != nil else { reachBox(reach); return }
        let changed = !reachGiven || reach != self.reach
        if !reachGiven { more.reachGiven = true }
        // The scroller's frame and offset move as one: inside an animation UIKit has open, only if the last frame showed it
        moveOrPlace { reachScroll(reach) }
        // A grouped list's geometry and reported margins follow a standalone reach change now, not at its next batch;
        // `writeTerms()` settles once after D14's writer updates its allowance.
        if settleGrouped, changed, groupedOwner { presenter?.groupedLists?.geometryChanged(id) }
    }

    /// The scroll view's move for D13 reach.
    func reachScroll(_ reach: UIEdgeInsets) {
        guard let sv = scrollView, reach != self.reach else { return }
        let top = sv.contentOffset.y + scrollTopInset(sv), left = sv.contentOffset.x + scrollLeftInset(sv)
        let mark = presenter?.collections.portMark(id)
        defer { if let mark { presenter?.collections.portMoved(id, since: mark) } }
        more.reach = reach
        // A layout transition's surface that took the clip over keeps it until it ends (`endSurface`)
        if surface?.clippedSelf != true, clipsToBounds != clipsItself { clipsToBounds = clipsItself }
        sv.frame = scrollFrame
        syncScrollCorner()
        fitScroll()
        ScrollView.writingOffset {
            sv.contentOffset = PixelGrid.offset(CGPoint(x: left - scrollLeftInset(sv), y: top - scrollTopInset(sv)), in: sv, clamped: false)
        }
    }
}
#endif
