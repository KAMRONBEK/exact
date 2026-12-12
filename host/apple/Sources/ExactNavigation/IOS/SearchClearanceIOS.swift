// @ref LLP 1127.000 D2 and LLP 1123 D7 — what a paired search's floating field and keys occupy.
#if os(iOS)
import ExactKit
import UIKit

enum SearchClearance {
    struct Occupancy {
        var keyboard: CGRect = .null
        var docked = false
        var bar: CGRect = .null

        func bottomDepth(in port: CGRect) -> CGFloat {
            guard !port.isEmpty else { return 0 }
            let keys = docked ? keyboard.intersection(port) : .null
            let search = bar.intersection(port)
            let reachesBottom = !search.isNull && search.maxY >= port.maxY - 1
            let aboveKeys = !search.isNull && !keys.isNull && bar.maxY <= keyboard.maxY && bar.maxY >= keyboard.minY - bar.height
            let obstruction = reachesBottom || aboveKeys ? keys.union(search) : keys
            return obstruction.isNull ? 0 : max(0, port.maxY - obstruction.minY)
        }

        func floatingKeyboard(in port: CGRect) -> CGRect? {
            let overlap = keyboard.intersection(port)
            return docked || overlap.isEmpty ? nil : overlap
        }
    }

    /// Whether `node` ignores the keyboard's safe area (`-exact-safe-area-ignore`).
    static func ignoresKeyboard(_ node: NodeView) -> Bool {
        Int(node.style["safe_area_ignore"]?.number ?? 0) & 2 != 0
    }
}

extension NavigationHost {
    func searchOccupancy(in view: UIView, ordinaryBottom: CGFloat? = nil) -> SearchClearance.Occupancy? {
        guard let split, let search = split.pairedSearch, search.controller.isActive, splitPrimaryExposed,
              let window = view.window, split.controller.viewIfLoaded?.window === window else { return nil }
        var occupancy = SearchClearance.Occupancy()
        // The window's sampler follows the keyboard as it moves, where a view's own guide moves only when that view lays out
        if let keys = KeyboardSampleIOS.install(in: window).sample, keys.frame.intersects(window.bounds) {
            occupancy.keyboard = view.convert(keys.frame, from: window)
            occupancy.docked = keys.docked
        }
        let bar = search.controller.searchBar
        // Where UIKit puts the floating search field into the receiving view's bottom safe area (folded search
        // results and toolbar search with keys down or up), read UIKit's clearance directly instead of measuring views.
        // UIKit adds no search band to `split.detail` while expanded results show there.
        let inDetail = split.resultsInDetail && split.detail.viewIfLoaded.map { view.isDescendant(of: $0) } == true
        if !inDetail, let ordinaryBottom, let band = Self.uikitSearchBand(in: view, ordinaryBottom: ordinaryBottom, occupancy: occupancy) {
            occupancy.bar = band
        } else if bar.window === window, !bar.bounds.isEmpty, !sequence(first: bar as UIView, next: \.superview).contains(where: {
            $0 is UINavigationBar || $0 is UIToolbar || $0.isHidden || $0.alpha < 0.01
        }) {
            // A search bar integrated in a navigation or toolbar already participates
            // in platform fitting. The floating UISearchBar publishes its own bounds.
            occupancy.bar = view.convert(bar.bounds, from: bar)
        } else if occupancy.docked, let field = Self.fieldOverKeys(bar.searchTextField, keys: occupancy.keyboard, in: view) {
            occupancy.bar = field
        }
        return occupancy
    }

    /// The paired search's ordinary bottom band, search and occupancy when `route` is its owner on top of the sidebar's
    /// stack while the search is active and the sidebar shows. Detail, inspector, pushed sidebar routes and presented
    /// sheets return `nil`, so they keep their own D7 policy (LLP 1123 D3, D7, "Paired search"; LLP 1127.000 D2).
    func pairedSearchOccupancy(for route: RouteController, in view: UIView) -> (bottom: CGFloat, search: HeaderSearch, occupancy: SearchClearance.Occupancy)? {
        guard let split, let search = split.pairedSearch,
              route === split.searchOwner, route.surface === view,
              let nav = route.navigationController, nav === split.list, nav.topViewController === route,
              let stack = nav.viewIfLoaded, stack.window === view.window else { return nil }
        let foot = stack.convert(CGPoint(x: stack.bounds.minX, y: stack.bounds.maxY - stack.safeAreaInsets.bottom), to: view)
        let bottom = max(0, view.bounds.maxY - foot.y)
        guard let occupancy = searchOccupancy(in: view, ordinaryBottom: bottom) else { return nil }
        return (bottom, search, occupancy)
    }

    /// The search owner as the visible fallback list, which takes the paired search's rule while the results hide.
    func pairedFallbackOccupancy(for route: RouteController, in view: UIView) -> (bottom: CGFloat, occupancy: SearchClearance.Occupancy)? {
        guard let (bottom, search, occupancy) = pairedSearchOccupancy(for: route, in: view), search.results?.visible != true else { return nil }
        return (bottom, occupancy)
    }

    /// The search-field band UIKit itself adds to `view.safeAreaInsets.bottom`, excluding Exact's own safe-area
    /// contributions, whenever it extends past both `ordinaryBottom` and any docked keyboard overlapping `view`.
    private static func uikitSearchBand(in view: UIView, ordinaryBottom: CGFloat, occupancy: SearchClearance.Occupancy) -> CGRect? {
        let ledger = ViewPresentation.controller(for: view, layout: true).flatMap { ContributionsIOS.existing(on: $0) }
        if ledger?.writing == true { return nil }
        let contribution = ledger?.entries.reduce(CGFloat(0)) { $0 + $1.effect.bottom } ?? 0
        let raw = max(0, view.safeAreaInsets.bottom - contribution)
        let keysOverlap = occupancy.docked ? occupancy.keyboard.intersection(view.bounds) : .null
        let keysDepth = keysOverlap.isNull ? 0 : max(0, view.bounds.maxY - keysOverlap.minY)
        guard raw > max(ordinaryBottom, keysDepth) + 0.5 else { return nil }
        return CGRect(x: view.bounds.minX, y: view.bounds.maxY - raw, width: view.bounds.width, height: raw)
    }

    /// The band occupied by the search field UIKit floats above the docked keys when UIKit adds no search clearance to
    /// `view.safeAreaInsets.bottom` (such as detail-column results on an open iPhone Duo, iOS 26+). The text field sits
    /// centred inside its glass capsule above the keys, so mirroring its bottom margin to the keys above its top clears
    /// the capsule and matches UIKit's own folded safe-area band without walking UIKit's private views.
    private static func fieldOverKeys(_ field: UISearchTextField, keys: CGRect, in view: UIView) -> CGRect? {
        guard field.window === view.window, !field.isHidden, !keys.isNull else { return nil }
        let shown = view.convert(field.bounds, from: field)
        guard shown.height > 0, shown.maxY <= keys.minY + 1, shown.maxY >= keys.minY - 2 * shown.height else { return nil }
        // Mirror the field's bottom gap to the keys above its top: clears the capsule by 8 pt on open Duo (UIKit's folded band clears it by 10 pt), whereas a 10 pt cap would end flush with the capsule.
        let top = min(shown.minY, 2 * shown.midY - keys.minY)
        let bottom = max(shown.maxY, keys.minY)
        return CGRect(x: shown.minX, y: top, width: shown.width, height: bottom - top)
    }
}
#endif
