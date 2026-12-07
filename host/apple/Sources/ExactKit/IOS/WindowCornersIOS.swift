#if os(iOS) || os(tvOS)
import ObjectiveC
import UIKit

/// A window's rounded corners as UIKit gives them (LLP 1123 D10), which the kernel places each box against for its
/// corner variants. UIKit names no radius on a screen, a trait collection or a scene: a view with a
/// container-concentric corner configuration reports its own, and one that fills its window reports the window's.
/// So each window holds one such view, clear and behind its others, made with the window's first owner sample.
package enum WindowCornersIOS {
    nonisolated(unsafe) private static var key: UInt8 = 0

    /// The window's size and its corner radii, top left, top right, bottom right, bottom left; `nil` before iOS 26.
    package static func corners(of window: UIWindow) -> OwnerUpdateWire.Corners? {
        guard #available(iOS 26.0, tvOS 26.0, *) else { return nil }
        let reader = reader(in: window)
        if reader.frame != window.bounds { reader.frame = window.bounds }
        reader.layoutIfNeeded()
        let radii = [UIRectCorner.topLeft, .topRight, .bottomRight, .bottomLeft].map { reader.effectiveRadius(corner: $0) }
        return OwnerUpdateWire.Corners(size: window.bounds.size, radii: radii)
    }

    /// Whether `view` is the reader this file put in its window.
    package static func isReader(_ view: UIView) -> Bool {
        view.window.flatMap { objc_getAssociatedObject($0, &key) as? UIView } === view
    }

    @available(iOS 26.0, tvOS 26.0, *)
    private static func reader(in window: UIWindow) -> UIView {
        if let reader = objc_getAssociatedObject(window, &key) as? UIView, reader.superview === window { return reader }
        let reader = UIView(frame: window.bounds)
        reader.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        reader.isUserInteractionEnabled = false
        reader.accessibilityElementsHidden = true
        reader.cornerConfiguration = .corners(radius: .containerConcentric())
        window.insertSubview(reader, at: 0)
        objc_setAssociatedObject(window, &key, reader, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        return reader
    }
}
#endif
