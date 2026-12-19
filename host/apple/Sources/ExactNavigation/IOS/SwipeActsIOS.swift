// The person's swipe back is their act (LLP 1123 D6). UIKit begins the swipe's transition after the window's
// dispatch of the touch its pop recognizer recognized, so the touch's act is over by then: the transition opens its
// own act where one of the stack's pop recognizers is tracking the person's finger, which an interactive pop the app
// drives has none of. The act rides the transition to its end, the end's deferrals included (a departing search
// field's end of editing, a split's move, a paired split's projection), and ends once the owners' sample has been
// told there (`completeTransition`, or `settleSplitProjection` for a paired split's column): after the Back a
// committed swipe takes has landed, or the geometry a swipe let go restores.
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

extension NavigationHost {
    func endingSwipe(_ transition: UIViewControllerTransitionCoordinator, on nav: UINavigationController) {
        // Capture the source before a batch can remove it during the drag.
        var swipe = transition.initiallyInteractive ? popSource(transition, on: nav) : nil
        var carried = swipeAct(transition, on: nav)
        #if os(iOS)
        // The zoom source accepts taps while the spring is still settling. Follow the committed
        // pop before a second push of the same URL, leaving stack writes to the animation's end.
        if #available(iOS 18.0, *), swipe?.node.props["navigationSource"]?.isEmpty == false,
           transition.viewController(forKey: .from)?.preferredTransition != nil {
            transition.notifyWhenInteractionChanges { [weak self, weak nav, weak transition] context in
                guard !context.isCancelled, let self, let presenter = livePresenter, let nav, let transition,
                      nav.transitionCoordinator === transition, nav.topViewController === context.viewController(forKey: .to),
                      follows(nav), !presenter.modalHost.inTransition, !splitsAdapting, !splitRecordsPending,
                      let source = swipe, selectedKey == source.key, let route = selectedStack.last,
                      route.node === source.node, route.search?.field?.headerField?.isEditing != true else { return }
                // Completion must not mistake a fresh visit at the same depth for a replacement.
                func commit() {
                    swipe = nil
                    if !self.followPops(recorded: [route]) { swipe = source }
                }
                guard let act = carried else { return commit() }
                act.run {
                    carried = CarriedAct(in: presenter.session)
                    commit()
                }
            }
        }
        #endif
        transition.animate(alongsideTransition: nil) { [weak self, weak nav] context in
            guard let self, livePresenter != nil, let nav else { return }
            func end() { self.transitionEnded(nav, swipe: swipe, cancelled: context.isCancelled) }
            guard let carried else { return end() }
            carried.run(end)
        }
    }

    /// The act of the person's swipe that began `transition` on `nav`, opened and carried to what runs at the
    /// transition's end; nil where no swipe began it.
    func swipeAct(_ transition: UIViewControllerTransitionCoordinator, on nav: UINavigationController) -> CarriedAct? {
        transition.initiallyInteractive && swiping(nav) ? presenter.personAct { CarriedAct(in: presenter.session) } : nil
    }

    /// Whether the person's finger drives one of `nav`'s pop recognizers, from the edge or, on iOS 26, the content.
    private func swiping(_ nav: UINavigationController) -> Bool {
        #if os(iOS)
        var recognizers = [nav.interactivePopGestureRecognizer]
        if #available(iOS 26.0, *) { recognizers.append(nav.interactiveContentPopGestureRecognizer) }
        return recognizers.contains { $0.map { [.began, .changed, .ended].contains($0.state) } == true }
        #else
        return false
        #endif
    }
}
#endif
