// @ref LLP 1075.003 §9.10 — UIKit reads each history row from the route's own item.
#if os(iOS)
import CExact.BackHistory
import ExactKit
import UIKit

struct BackHistory {
    var title: String?
    var mode: UINavigationItem.BackButtonDisplayMode = .default

    private static func usable(_ label: String?) -> String? {
        guard let label, !label.unicodeScalars.allSatisfy({ exact_history_blank_scalar($0.value) != 0 }) else { return nil }
        return label
    }

    init(authored: String?, heading: String?, head: String?, fillFromHeading: Bool = false) {
        if authored == "" { mode = .minimal }
        // The iPhone Duo's vertical bar (iOS 27.1) reads only `backButtonTitle`
        // for its Back's accessibility label; elsewhere UIKit reads the route's
        // title itself and `backButtonTitle` stays nil until authored.
        else { title = authored ?? (fillFromHeading ? Self.usable(heading) : nil) }
        if Self.usable(heading) == nil, Self.usable(authored) == nil, let head = Self.usable(head) {
            title = head
            if mode == .default { mode = .generic }
        }
    }
}

extension NavigationHost {
    /// The control `navigationBack` names in `route`, which UIKit's back button stands for on a pushed route.
    func namedBackControl(in route: RouteController) -> NodeView? {
        guard let name = backName else { return nil }
        return presenter.carrying("id").first { $0.props["id"] == name && presenter.authored($0, inside: route.node) }
    }

    @discardableResult
    func projectBack(_ route: RouteController, before successor: RouteController?, heading: String?, in nav: UINavigationController) -> Bool {
        guard controllers[route.node.id] === route, presenter.views[route.node.id] === route.node else { return false }
        let control = barShows(nav) ? successor.flatMap { namedBackControl(in: $0) } : nil
        control?.rejectNativeActiveProperties(on: "UIKit back button")
        let vertical = route.inVerticalBar || nav.traitCollection.placesVerticalBar
            || (tabController?.tabBar.traitCollection.placesVerticalBar ?? false)
        let desired = BackHistory(authored: control.map { HeaderShape.Item($0).title },
                                  heading: heading, head: route.node.props["headTitle"],
                                  fillFromHeading: vertical)
        let old = route.backHistory
        // Leave UIKit's item alone until there is a title or mode to project.
        let titleChanged = old?.title != desired.title
        let modeChanged = (old?.mode ?? .default) != desired.mode
        guard titleChanged || modeChanged else { return false }
        route.backHistory = desired
        if titleChanged { route.navigationItem.backButtonTitle = desired.title }
        if modeChanged { route.navigationItem.backButtonDisplayMode = desired.mode }
        route.projected = nil
        return true
    }

    /// A nested detail controller and UIKit's More items are native neighbors,
    /// with no authored successor control of their own; a split's list root
    /// carries its detail's first route's (`splitFirstDetail`).
    func reconcileBackHistory(in nav: UINavigationController) {
        guard stacks[ObjectIdentifier(nav)] != nil else { return }
        let items = nav.viewControllers
        for (index, item) in items.enumerated() {
            guard let route = item as? RouteController, let source = route.projectedSource else { continue }
            let successor = (items.indices.contains(index + 1) ? items[index + 1] as? RouteController : nil) ?? (index == 0 ? splitFirstDetail(of: nav) : nil)
            if projectBack(route, before: successor, heading: source.bar == .hidden ? nil : source.title, in: nav) {
                hatchRoute(route, in: nav, source: source, scroll: contentScrollView(of: route))
            }
        }
    }
}
#endif
