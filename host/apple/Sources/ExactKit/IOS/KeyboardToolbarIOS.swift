// @ref LLP 1008 §9.1 — the keyboard as a content inset (overlays-content).
// Under `interactive-widget="overlays-content"` the keyboard covers the
// viewport rather than resizing it, as CSS has it: nothing is laid out again
// as the keyboard moves. A `role="toolbar" toolbarPlacement="keyboard"`
// rides the keyboard's top instead, moved by a transform set inside the
// keyboard's own animation (Presenter.refitKeyboard), so it moves with its
// duration and curve, finger-driven dismissal included. The scrollers that
// end where it starts take its lift as their keyboard term, which D14's
// writer sets (LLP 1123 D7, D14). This is how UIKit apps (Signal's input
// toolbar, pinned to the keyboard layout guide over a collection view's
// bottom inset) do it.
#if os(iOS) || os(tvOS)
import UIKit

final class KeyboardToolbars {
    unowned let presenter: Presenter
    private var lifted = Set<UInt32>()
    init(_ presenter: Presenter) { self.presenter = presenter }

    func reset() {
        lifted.removeAll()
    }

    /// The keyboard now covers `overlap` points of the viewport's bottom.
    func ride(overlap: CGFloat) {
        let toolbars = presenter.keyboardPolicy == "overlays-content" ? presenter.carrying("toolbarPlacement").filter {
            guard $0.props["toolbarPlacement"] == "keyboard", !$0.isHidden, $0.window != nil else { return false }
            if !ExactEnv.authoredChrome, let route = ViewPresentation.controller(for: $0, layout: true) as? any RouteSurface {
                return presenter.ownsKeyboard(in: route.surface)
            }
            return true
        } : []
        var still = Set<UInt32>()
        for bar in toolbars {
            guard let window = bar.window else { continue }
            // From its laid-out box, which its reach draws past into the band (LLP 1123 D7, D13)
            var box = bar.convert(bar.laidOutBox, to: window)
            // Work from the authored position, not the lift already applied
            // on a previous keyboard frame. Convert the outer translation
            // through the same parent/context transforms as applyTransform.
            if bar.keyboardLift != 0, let parent = bar.superview {
                let origin = parent.convert(CGPoint.zero, to: window)
                let shifted = parent.convert(CGPoint(x: bar.contextTransform.c * bar.keyboardLift,
                                                      y: bar.contextTransform.d * bar.keyboardLift), to: window)
                box = box.offsetBy(dx: shifted.x - origin.x, dy: shifted.y - origin.y)
            }
            // The bar's own bottom padding already clears the home indicator;
            // it rises only by what the keyboard covers above that.
            let viewportBottom = presenter.viewport.convert(presenter.viewport.bounds.inset(by: presenter.pageMargins), to: window).maxY
            let keyboardTop = presenter.keyboardTop ?? (viewportBottom - overlap)
            let lift = presenter.keyboardTop == nil && overlap == 0 ? 0 : max(0, box.maxY - keyboardTop - bar.padding("bottom"))
            if bar.keyboardLift != lift { bar.keyboardLift = lift; bar.applyTransform() }
            if lift > 0 { still.insert(bar.id) }
        }
        for id in lifted.subtracting(still) {
            guard let bar = presenter.views[id], bar.keyboardLift != 0 else { continue }
            bar.keyboardLift = 0; bar.applyTransform()
        }
        lifted = still
    }
}
#endif
