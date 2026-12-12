// @ref LLP 1094.002 D5 — AppKit's spring loading (`NSSpringLoadingDestination`, with no
// timer of ours), keeping one registered receiver per region. A scroller's `DropClipView`
// receives for the scroller and its `RunnerTableView`s, and resolves a table's rows, the
// controls nested in a row other than text editors, and the gaps between rows. Outside
// scrollers a `NodeView` receives. A native text editor (`FieldEditor`, `Field`, `TextArea`)
// keeps AppKit's own registration and forwards here: it has no target while native text
// insertion owns the drag, and reaches an enclosing node that declares `springload` only
// while Exact claims the drag over the editor.
#if os(macOS)
import AppKit

enum SpringLoadMac {
    private struct TargetIdentity: Equatable {
        let view: ObjectIdentifier
        let renewals: Int
        let row: Int?
    }

    private enum Target {
        case tableRow(feed: TableFeed, row: Int, cell: TableRowCell?, node: NodeView, dropNode: NodeView?, renewals: Int)
        case node(NodeView, renewals: Int)

        var identity: TargetIdentity {
            switch self {
            case .tableRow(_, let row, _, let node, _, let renewals):
                return TargetIdentity(view: ObjectIdentifier(node), renewals: renewals, row: row)
            case .node(let node, let renewals):
                return TargetIdentity(view: ObjectIdentifier(node), renewals: renewals, row: nil)
            }
        }
    }

    private final class WeakReceiver {
        weak var view: NSView?
        init(_ view: NSView) { self.view = view }
    }

    nonisolated(unsafe) private static var active: (sequence: Int, identity: TargetIdentity, target: Target, receiver: WeakReceiver)?
    nonisolated(unsafe) private static weak var highlightedNode: NodeView?
    nonisolated(unsafe) private static weak var highlightedCell: TableRowCell?

    /// Clears the spring a drag is arming, or only the one over `presenter`'s nodes, so that a session that ends
    /// in one window leaves another window's spring armed
    static func reset(of presenter: Presenter? = nil) {
        if let presenter, let active {
            let node: NodeView
            switch active.target {
            case .tableRow(_, _, _, let rowNode, _, _): node = rowNode
            case .node(let target, _): node = target
            }
            guard node.presenter === presenter || node.presenter == nil else { return }
        }
        applyHighlight(.none)
        active = nil
    }

    static func entered(_ receiver: NSView, _ info: NSDraggingInfo) -> NSSpringLoadingOptions {
        update(receiver, info)
    }

    static func updated(_ receiver: NSView, _ info: NSDraggingInfo) -> NSSpringLoadingOptions {
        update(receiver, info)
    }

    private static func update(_ receiver: NSView, _ info: NSDraggingInfo) -> NSSpringLoadingOptions {
        let next = resolveTarget(for: receiver, info: info)
        let seq = info.draggingSequenceNumber
        if let prev = active, prev.sequence == seq, prev.identity != next?.identity {
            applyHighlight(.none)
            info.resetSpringLoading()
        }
        guard let next else {
            applyHighlight(.none)
            active = nil
            return []
        }
        active = (seq, next.identity, next, WeakReceiver(receiver))
        return .enabled
    }

    static func highlightChanged(_ info: NSDraggingInfo) {
        guard let current = active, current.sequence == info.draggingSequenceNumber else {
            applyHighlight(.none)
            return
        }
        applyHighlight(info.springLoadingHighlight, target: current.target)
    }

    static func activated(_ activated: Bool, _ info: NSDraggingInfo) {
        applyHighlight(.none)
        guard activated, let current = active, current.sequence == info.draggingSequenceNumber,
              let receiver = current.receiver.view,
              let live = resolveTarget(for: receiver, info: info),
              live.identity == current.identity else { return }
        switch current.target {
        case .tableRow(let feed, let row, _, let node, let dropNode, let renewals):
            guard isLiveTableRow(feed: feed, row: row, node: node, dropNode: dropNode, renewals: renewals, info: info) else { return }
            feed.pressRow(row)
        case .node(let node, let renewals):
            guard isLiveNode(node, renewals: renewals, info: info) else { return }
            node.presenter?.press(node.id)
        }
    }

    static func exited(_ info: NSDraggingInfo) {
        guard active?.sequence == info.draggingSequenceNumber else { return }
        applyHighlight(.none)
        active = nil
    }

    static func ended(sequence: Int?) {
        if let sequence, let current = active, current.sequence != sequence { return }
        applyHighlight(.none)
        active = nil
    }

    private static func applyHighlight(_ level: NSSpringLoadingHighlight, target: Target? = nil) {
        if highlightedNode != nil {
            highlightedNode?.springLoadingHighlight = .none
            highlightedNode = nil
        }
        if highlightedCell != nil {
            highlightedCell?.springLoadingHighlight = .none
            highlightedCell = nil
        }
        guard level != .none, let target else { return }
        switch target {
        case .tableRow(_, _, let cell, let node, _, _):
            if let cell {
                cell.springLoadingHighlight = level
                highlightedCell = cell
            } else {
                node.springLoadingHighlight = level
                highlightedNode = node
            }
        case .node(let node, _):
            // Draw no highlight on a node that hears `dragenter` or `dragover`, as the app paints its hover from them
            guard !node.handlers.contains("dragenter"), !node.handlers.contains("dragover") else { return }
            node.springLoadingHighlight = level
            highlightedNode = node
        }
    }

    // MARK: Target resolution, with no `as? NodeView` cast (`scripts/seam-ratchets.mjs` caps them)

    private static func resolveTarget(for receiver: NSView, info: NSDraggingInfo) -> Target? {
        // Find no target over a native text editor while native text insertion owns the drag (LLP 1094.002 D5), also
        // when AppKit still reports to the clip after scrolling brought the editor under a drag held still (LLP 1094.000 D15)
        if receiver is DropClipView, let under = FileDrag.hit(at: info.draggingLocation, in: receiver.window),
           under is FieldEditor || under is TextArea || under is Field, FileDrag.fieldKeepsNative(under, info) {
            return nil
        }
        if receiver is FieldEditor || receiver is TextArea || receiver is Field {
            guard !FileDrag.fieldKeepsNative(receiver, info) else { return nil }
            let presenter = presenterFor(view: receiver)
            guard let presenter else { return nil }
            return springNode(startingAt: receiver, in: presenter, info: info)
        }

        // The scroller's one receiver, `DropClipView`, looks for a `RunnerTableView` row under the
        // point, and for a node nested in that row before the row itself. A gap, or a scroller
        // without a table, goes to `FileDrag.hit`.
        if let clip = receiver as? DropClipView, let presenter = clip.presenter {
            if let window = clip.window,
               let feed = tableFeed(under: info.draggingLocation, in: clip, presenter: presenter) {
                let table = feed.table
                let local = table.convert(info.draggingLocation, from: nil)
                let rowIndex = table.row(at: local)
                if rowIndex >= 0, let mounted = feed.row(at: rowIndex) {
                    let pressing = feed.pressing(mounted)
                    let rowNode = pressing ?? mounted.node
                    // A node nested in this row's `TableRowCell` comes before the row
                    if let hit = FileDrag.hit(at: info.draggingLocation, in: window) {
                        let nodesById = Dictionary(presenter.views.values.map { (ObjectIdentifier($0), $0) }, uniquingKeysWith: { first, _ in first })
                        var cur: NSView? = hit
                        while let view = cur, !(view is TableRowCell), !(view is NSTableView) {
                            if let candidate = nodesById[ObjectIdentifier(view)] {
                                if candidate === mounted.node || candidate === rowNode { break }
                                if !candidate.disabled && !candidate.formDisabled && !candidate.inert {
                                    if candidate.props["springload"] == "true" {
                                        guard !candidate.handlers.contains("drop") || FileDrag.accepts(candidate, info) else { return nil }
                                        return .node(candidate, renewals: candidate.renewals)
                                    }
                                    // A nested node that declares `drop` without `springload` owns the point
                                    if candidate.handlers.contains("drop") { return nil }
                                }
                            }
                            cur = view.superview
                        }
                    }
                    // Otherwise the row owns the point
                    let dropNode = rowNode.handlers.contains("drop") ? rowNode : (mounted.node.handlers.contains("drop") ? mounted.node : nil)
                    guard rowNode.props["springload"] == "true", !rowNode.disabled, !rowNode.formDisabled, !rowNode.inert else { return nil }
                    if let dropNode, !FileDrag.accepts(dropNode, info) { return nil }
                    let cell = table.rowView(atRow: rowIndex, makeIfNecessary: false)?.view(atColumn: 0) as? TableRowCell
                    return .tableRow(feed: feed, row: rowIndex, cell: cell, node: rowNode, dropNode: dropNode, renewals: rowNode.renewals)
                }
            }
            guard let hit = FileDrag.hit(at: info.draggingLocation, in: clip.window) else { return nil }
            return springNode(startingAt: hit, in: presenter, info: info)
        }

        // A `NodeView` receiver outside scrollers
        let hit = FileDrag.hit(at: info.draggingLocation, in: receiver.window) ?? receiver
        guard let presenter = presenterFor(view: hit) ?? presenterFor(view: receiver) else { return nil }
        return springNode(startingAt: hit, in: presenter, info: info)
    }

    /// The feed of the table the drag is over: the nearest table above the view the window hit-tests at the point,
    /// so that a view covering a row, or a table over another, keeps the row behind it from springing
    private static func tableFeed(under windowPoint: NSPoint, in clip: DropClipView, presenter: Presenter) -> TableFeed? {
        guard var view = FileDrag.hit(at: windowPoint, in: clip.window) else { return nil }
        while !(view is NSTableView) {
            guard let parent = view.superview, view !== clip else { return nil }
            view = parent
        }
        return presenter.tables.feeds.values.first { $0.table === view && view.isDescendant(of: clip) }
    }

    private static func presenterFor(view: NSView) -> Presenter? {
        if let clip = view as? DropClipView { return clip.presenter }
        let target: NSView = (view as? FieldEditor)?.delegate as? NSView ?? view
        if let clip = target.enclosingScrollView?.contentView as? DropClipView, let p = clip.presenter { return p }
        return FileDrag.presenterOwning(target)
    }

    private static func springNode(startingAt view: NSView, in presenter: Presenter, info: NSDraggingInfo) -> Target? {
        let nodesById = Dictionary(presenter.views.values.map { (ObjectIdentifier($0), $0) }, uniquingKeysWith: { first, _ in first })
        var at: NSView? = (view as? FieldEditor)?.delegate as? NSView ?? view
        while let current = at {
            let node = nodesById[ObjectIdentifier(current)]
            if let node, !node.inert, !node.disabled {
                if node.props["springload"] == "true" {
                    if node.handlers.contains("drop"), !FileDrag.accepts(node, info) { return nil }
                    return .node(node, renewals: node.renewals)
                }
                // Spring-load no ancestor of an enabled node that declares `drop` without `springload`
                if node.handlers.contains("drop") { return nil }
            }
            at = FileDrag.parent(of: current, node: node)
        }
        return nil
    }

    private static func isLiveTableRow(
        feed: TableFeed,
        row: Int,
        node: NodeView,
        dropNode: NodeView?,
        renewals: Int,
        info: NSDraggingInfo
    ) -> Bool {
        guard let presenter = node.presenter,
              presenter.views[node.id] === node,
              node.renewals == renewals,
              node.props["springload"] == "true",
              !node.disabled, !node.formDisabled, !node.inert,
              let mounted = feed.row(at: row),
              (feed.pressing(mounted) ?? mounted.node) === node else { return false }
        if let dropNode {
            guard presenter.views[dropNode.id] === dropNode, FileDrag.accepts(dropNode, info) else { return false }
        }
        return true
    }

    private static func isLiveNode(_ node: NodeView, renewals: Int, info: NSDraggingInfo) -> Bool {
        guard let presenter = node.presenter,
              presenter.views[node.id] === node,
              node.renewals == renewals,
              node.props["springload"] == "true",
              !node.disabled, !node.formDisabled, !node.inert else { return false }
        if node.handlers.contains("drop"), !FileDrag.accepts(node, info) { return false }
        return true
    }
}
#endif
