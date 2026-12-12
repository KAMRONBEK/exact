// A native view's clearance and lent scroll views on AppKit (LLP 1123 D15): what is still owed in the view after reach,
// written to the view's own `additionalSafeAreaInsets` as Exact's tagged contribution beside the app's
// (`ContributionsMac`), where its declaration consents, and the scroll views it lends, which D14's writer claims; both
// given back before the module destroys the view, then its declaration's release runs.
#if os(macOS)
import AppKit
import ExactKit

extension NativeViews {
    /// Read the view's safe-area declaration as it mounts, and put the view in the node's box.
    func mountView(_ entry: NativeEntry, table: NativeTable) {
        guard let owner = entry.owner, let view = entry.view else { return }
        entry.safeArea = entry.handle.flatMap { table.safeArea?($0) }.flatMap {
            NativeSafeArea(Unmanaged<NSDictionary>.fromOpaque($0).takeRetainedValue())
        }
        entry.lent = entry.safeArea?.scrollViews.map { LentScrollMac(view: $0.view, layout: $0.layout) } ?? []
        owner.addSubview(view)
        if let terms = owner.presenter?.ownerTerms.nativeTerms[entry.id] {
            syncSafeArea(owner, terms: terms)
        }
    }

    /// Clear `owed` in node `id`'s native view, in the view's own coordinates, through its own additional safe-area
    /// insets, where its declaration consents; whether it did. `syncSafeArea` writes the same from the kernel's terms;
    /// tests call this directly.
    @discardableResult
    package func clear(_ id: UInt32, owed: NSEdgeInsets) -> Bool {
        guard let entry = entries[id], entry.safeArea?.adjustsAdditionalSafeAreaInsets == true, let view = entry.view else { return false }
        ContributionsMac.of(view).write(Self.clearance(of: id), owed)
        return true
    }

    /// Give back what the host wrote and borrowed for `entry`'s view, its clearance and its lent scroll views'
    /// properties, then run its declaration's release.
    func releaseSafeArea(_ entry: NativeEntry) {
        guard let declared = entry.safeArea else { return }
        if let view = entry.view, let ledger = ContributionsMac.existing(on: view) {
            ledger.write(Self.clearance(of: entry.id), NSEdgeInsetsZero)
        }
        entry.lent.forEach { $0.release() }
        declared.release()
    }

    /// The scroll views node `id`'s native view lends, which `syncSafeArea` writes through D14's writer.
    package func lent(of id: UInt32) -> [LentScrollMac] { entries[id]?.lent ?? [] }

    /// Applies D15 safe-area clearance and lent scroll view writes for `owner` from the kernel's
    /// `nativeTerms` (LLP 1123 D15), or releases them when `terms` is `nil`.
    func syncSafeArea(_ owner: NodeView, terms: ScrollTerms?) {
        guard let entry = entries[owner.id] else { return }
        guard let terms else {
            if let view = entry.view, let ledger = ContributionsMac.existing(on: view) {
                ledger.write(Self.clearance(of: entry.id), NSEdgeInsetsZero)
            }
            entry.lent.forEach { $0.release() }
            return
        }
        guard owner.window != nil,
              let ownerView = owner.presenter?.ownerTerms.ownerView(of: owner) else { return }
        for (i, lent) in entry.lent.enumerated() {
            let anchor = i < (entry.safeArea?.scrollViews.count ?? 0) ? entry.safeArea?.scrollViews[i].anchor : nil
            let policyNode = anchor.flatMap { id in owner.presenter?.views.values.first { $0.props["id"] == id } } ?? owner
            lent.write(in: ownerView, terms: terms, rows: .init(style: policyNode.style))
        }
        if entry.safeArea?.adjustsAdditionalSafeAreaInsets == true,
           let view = entry.view, view.window != nil {
            let band = ScrollInsetsMac.band(of: view, in: ownerView)
            let containers = terms.container(band: band)
            let own = ContributionsMac.existing(on: view)?.insets(of: Self.clearance(of: entry.id)) ?? NSEdgeInsetsZero
            let inherited = [
                max(0, view.safeAreaInsets.top - own.top),
                max(0, view.safeAreaInsets.right - own.right),
                max(0, view.safeAreaInsets.bottom - own.bottom),
                max(0, view.safeAreaInsets.left - own.left),
            ]
            let owed = (0..<4).map { e in max(0, max(containers[e], terms.keyboard[e], 0) - inherited[e]) }
            clear(entry.id, owed: NSEdgeInsets(top: owed[0], left: owed[3], bottom: owed[2], right: owed[1]))
        }
    }

    private static func clearance(of id: UInt32) -> ContributionsMac.Identity { .init(node: id, operation: .nativeViewInsets) }
}
#endif
