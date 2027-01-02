// The scene rows, revisions and snapshots that the hot path tests build by hand.
enum SceneTable: UInt32 {
  case node = 1
  case paint = 2
  case cliprect = 3
  case paintorder = 4
  case scrollextent = 5
  // A direct reference to SceneTable.dialog must fail to compile in the shared applier.
  case sheet = 6
  case entry = 7
  case text = 8
  case textstyle = 9
  case textcolour = 10
  case heading = 11
  case authored = 12
  case label = 13
  case slop = 14
  case site = 16
  case transform = 17
  case boxshadow = 18
}

enum SceneKind: UInt32 {
  case box = 0
  case text = 1
  case pressable = 2
  case button = 3
  case field = 4
  case scroll = 5
  case progress = 6
  case select = 7
}

enum SceneTier: UInt32 {
  case nothing = 0
  case view = 1
}

enum SceneRole: UInt32 {
  case none = 0
  case button, heading, text, textbox, searchbox, list, listbox, listitem, row
  case treeitem, tree, table, grid, cell, gridcell, columnheader, rowheader
  case checkbox, radio, link, slider, meter, toolbar, region, group, dialog
  case main, navigation, complementary, search, article, note, tooltip, application, code, tab,
    option, tablist, radiogroup, log, image, menu
}

enum SceneFlag {
  static let disabled: UInt32 = 1 << 0
  static let focusable: UInt32 = 1 << 1
  static let pressable: UInt32 = 1 << 2
  static let nativeHover: UInt32 = 1 << 3
  static let fieldKey: UInt32 = 1 << 4
  static let fieldMultiline: UInt32 = 1 << 5
  static let scrolls: UInt32 = 1 << 6
  static let authoredInert: UInt32 = 1 << 7
  static let stickyTopHeader: UInt32 = 1 << 8
  static let autofocus: UInt32 = 1 << 9
  static let fieldPolicy: UInt32 = 1 << 10
  static let fieldReadonly: UInt32 = 1 << 11
  static let fieldEditable: UInt32 = 1 << 12
  static let fieldInput: UInt32 = 1 << 13
  static let fieldChange: UInt32 = 1 << 14
  static let scrollCompletion: UInt32 = 1 << 15
  static let layoutRtl: UInt32 = 1 << 18
}

struct ExactSceneHeader {
  var revision: UInt64 = 1
  var session: UInt64 = 1
  var generation: UInt32 = 1
  var whole: UInt32 = 1
  var roots: UInt32 = 0
  var tables: UInt64 = 0
}

struct ExactSceneNode {
  var node: UInt32
  var generation: UInt32 = 1
  var kind: UInt32 = SceneKind.box.rawValue
  var flags: UInt32 = 0
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
  var children_offset: UInt32 = 0
  var children_count: UInt32 = 0
  var frame: CGRect {
    CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height))
  }
}

struct ExactSceneClipRect {
  var node: UInt32 = 0
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
}

struct ExactScenePaintOrder {
  var node: UInt32 = 0
  var rank: UInt32 = 0
  var isolated: UInt32 = 0
}

struct ExactSceneScrollExtent {
  var node: UInt32 = 0
  var width: Float = 0
  var height: Float = 0
}

struct ExactSceneDialog {
  var node: UInt32 = 0
  var commanded: UInt32 = 0
}

struct ExactSceneRemoval {
  var table: UInt32
  var key: UInt64
}

struct ExactSceneTarget {
  var revision: UInt64
  var node: UInt32
  var generation: UInt32
}

struct ExactSceneTextColour {
  var light: UInt32 = 0
  var dark: UInt32 = 0
}

struct ExactSceneTextStyle {
  var alignment: UInt32 = 0
  var weight: UInt32 = 0
  var own_weight: UInt32 = 0
}

struct ExactSceneHeading {
  var size: Float = 13
  var weight: UInt32 = 0
}

struct ExactSceneAuthored {
  var state: UInt32 = 0
  var value: Int64 = 0
}

struct ExactSceneLabel {}
struct ExactSceneSlop {
  var top: Float = 0
  var left: Float = 0
  var bottom: Float = 0
  var right: Float = 0
}

struct ExactSceneEffect {
  var opacity: Float = 1
  var interactive: UInt32 = 1
  var disabled_styled: UInt32 = 0
}

struct ExactSceneSite {
  var node: UInt32
  var grouped_edges: UInt32 = 0
}

struct MacTextStyleExtra {
  var clamp: UInt32 = 0
  var direction: UInt32 = 0
  var overflow: UInt32 = 0
  var decoration: UInt32 = 0
  var numeric: UInt32 = 0
  var spacing: Float = 0
  var line_height_set: UInt32 = 0
  var line_height: Float = 0
  var slant: UInt32 = 0
  var whitespace: UInt32 = 0
  var family: UInt32 = 0
}

final class Revision {
  var tableMask: UInt64 { header.tables == 0 ? ~0 : header.tables }
  var entries: [ExactSceneEntry] = []
  var transforms: [ExactSceneTransform] = []
  var header = ExactSceneHeader()
  var nodes: [ExactSceneNode] = []
  var children: [UInt32] = []
  var removals: [ExactSceneRemoval] = []
  var paints: [UInt32: ExactScenePaint] = [:]
  var clips: [ExactSceneClipRect] = []
  var scroll_extents: [ExactSceneScrollExtent] = []
  var dialogs: [ExactSceneDialog] = []
  var paintorders: [UInt32: ExactScenePaintOrder] = [:]
  var presented: [UInt32] = []
  var raising: [UInt32] = []
  var roles: [ExactSceneAuthored] = []
  var sites: [ExactSceneSite] = []
}

final class Snapshot {
  var entries: [ExactSceneEntry] = []
  var transforms: [UInt32: ExactSceneTransform] = [:]
  var shadows = Set<UInt32>()
  var accentButton: UInt32?
  var wire = shadowWire
  var header = ExactSceneHeader()
  var nodes: [UInt32: ExactSceneNode] = [:]
  var childMap: [UInt32: [UInt32]] = [:]
  var parentMap: [UInt32: Int64] = [:]
  var roots: [UInt32] = []
  var paints: [UInt32: ExactScenePaint] = [:]
  var clips: [UInt32: ExactSceneClipRect] = [:]
  var sites: [UInt32: ExactSceneSite] = [:]
  var scrollExtents: [UInt32: ExactSceneScrollExtent] = [:]
  var dialogs: [UInt32: ExactSceneDialog] = [:]
  var paintorders: [UInt32: ExactScenePaintOrder] = [:]
  var inertSet: Set<UInt32> = []
  var authored: [UInt32: ExactSceneAuthored] = [:]
  var roles: [UInt32: SceneRole] = [:]
  var texts: [UInt32: String] = [:]
  var all: [UInt32] = []
  var hiddenRoots = Set<UInt32>()
  var hasHiddenRoots: Bool { !hiddenRoots.isEmpty }
  var scrollExtentCallCount = 0
  var childrenCallCount = 0

  func sideText(_ id: UInt32, _ table: SceneTable) -> String {
    table == .boxshadow && shadows.contains(id) ? wire : ""
  }
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func parent(_ id: UInt32) -> Int64 { parentMap[id] ?? -1 }
  func children(_ id: UInt32) -> [UInt32] {
    childrenCallCount += 1
    return childMap[id] ?? []
  }
  func withChildren<R>(_ id: UInt32, _ body: (UnsafeBufferPointer<UInt32>) -> R) -> R {
    (childMap[id] ?? []).withUnsafeBufferPointer(body)
  }
  func childCount(_ id: UInt32) -> Int { childMap[id]?.count ?? 0 }
  func firstChild(_ id: UInt32, only: Bool = false) -> UInt32? {
    guard !only || childMap[id]?.count == 1 else { return nil }
    return childMap[id]?.first
  }
  func inert(_ id: UInt32) -> Bool {
    var cur = Int64(id)
    while cur >= 0 {
      if inertSet.contains(UInt32(cur)) { return true }
      cur = parentMap[UInt32(cur)] ?? -1
    }
    return false
  }
  func hiddenByAuthor(_ id: UInt32) -> Bool { false }
  func isAccessibilityHidden(_ id: UInt32) -> Bool { inert(id) }
  func role(_ id: UInt32) -> SceneRole { roles[id] ?? .none }
  func name(_ id: UInt32) -> String { "" }
  func text(_ id: UInt32) -> String { texts[id] ?? "" }
  func font(_ id: UInt32) -> Float? { nil }
  func place(_ id: UInt32) -> Int? { all.firstIndex(of: id) }

  func tier(_ node: ExactSceneNode) -> SceneTier {
    if node.kind != SceneKind.box.rawValue || macTabContainer(self, node.node) { return .view }
    if let order = paintorders[node.node], order.rank != 1 || order.isolated != 0 {
      return .view
    }
    if paints[node.node] != nil || clips[node.node] != nil {
      return .view
    }
    if (node.flags & (SceneFlag.pressable | SceneFlag.focusable | SceneFlag.nativeHover)) != 0 {
      return .view
    }
    return .nothing
  }

  var seenTables: UInt64 = ~0
  func hasTable(_ table: SceneTable) -> Bool { seenTables & (1 << min(table.rawValue, 63)) != 0 }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    guard hasTable(table) else { return nil }
    switch table {
    case .transform: return transforms[id] as? T
    case .boxshadow: return shadows.contains(id) ? ExactSceneBoxShadow() as? T : nil
    case .authored: return authored[id] as? T
    case .paint: return paints[id] as? T
    case .cliprect: return clips[id] as? T
    case .site: return sites[id] as? T
    case .paintorder: return paintorders[id] as? T
    case .scrollextent: return scrollExtents[id] as? T
    case .sheet: return dialogs[id] as? T
    default: return nil
    }
  }

  func subtree(_ roots: [UInt32]) -> [UInt32] {
    var out: [UInt32] = []
    var stack = Array(roots.reversed())
    while let id = stack.popLast() {
      out.append(id)
      if let kids = childMap[id] {
        for c in kids.reversed() { stack.append(c) }
      }
    }
    return out
  }

  func scrollExtent(_ scroll: UInt32) -> CGSize {
    scrollExtentCallCount += 1
    func walk(_ ids: [UInt32], _ ox: CGFloat, _ oy: CGFloat) -> (CGFloat, CGFloat, CGFloat, CGFloat)
    {
      var (minX, minY, maxX, maxY) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
      for id in ids {
        guard let item = nodes[id] else { continue }
        if let d = dialogs[id], d.commanded != 0 { continue }
        let x = ox + CGFloat(item.x)
        let y = oy + CGFloat(item.y)
        let w = CGFloat(item.width)
        let h = CGFloat(item.height)
        minX = min(minX, x)
        maxX = max(maxX, x + w)
        minY = min(minY, y)
        maxY = max(maxY, y + h)
        if let kids = childMap[id], !kids.isEmpty,
          (item.flags & SceneFlag.scrolls) == 0, clips[id] == nil
        {
          let (ix0, iy0, ix1, iy1) = walk(kids, x, y)
          minX = min(minX, ix0)
          minY = min(minY, iy0)
          maxX = max(maxX, ix1)
          maxY = max(maxY, iy1)
        }
      }
      return (minX, minY, maxX, maxY)
    }
    let ext = scrollExtents[scroll]
    let ew = CGFloat(ext?.width ?? 0)
    let eh = CGFloat(ext?.height ?? 0)
    if ew > 0 && eh > 0 { return CGSize(width: ew, height: eh) }
    let (x0, y0, x1, y1) = walk(childMap[scroll] ?? [], 0, 0)
    return CGSize(width: ew > 0 ? ew : (x1 - x0), height: eh > 0 ? eh : (y1 - y0))
  }

  func apply(_ rev: Revision) throws -> [UInt32] {
    header = rev.header
    if header.whole != 0 || !rev.entries.isEmpty { entries = rev.entries }
    for row in rev.transforms { transforms[row.node] = row }
    if rev.header.whole != 0 {
      nodes.removeAll(keepingCapacity: true)
      childMap.removeAll(keepingCapacity: true)
      parentMap.removeAll(keepingCapacity: true)
      paints.removeAll(keepingCapacity: true)
      clips.removeAll(keepingCapacity: true)
      scrollExtents.removeAll(keepingCapacity: true)
      dialogs.removeAll(keepingCapacity: true)
      paintorders.removeAll(keepingCapacity: true)
      inertSet.removeAll(keepingCapacity: true)
    } else {
      for r in rev.removals {
        let id = UInt32(truncatingIfNeeded: r.key)
        switch r.table {
        case SceneTable.node.rawValue:
          nodes.removeValue(forKey: id)
          childMap.removeValue(forKey: id)
          parentMap.removeValue(forKey: id)
          paints.removeValue(forKey: id)
          clips.removeValue(forKey: id)
          scrollExtents.removeValue(forKey: id)
          dialogs.removeValue(forKey: id)
          paintorders.removeValue(forKey: id)
          inertSet.remove(id)
        case SceneTable.paint.rawValue: paints.removeValue(forKey: id)
        case SceneTable.cliprect.rawValue: clips.removeValue(forKey: id)
        case SceneTable.paintorder.rawValue: paintorders.removeValue(forKey: id)
        case SceneTable.scrollextent.rawValue: scrollExtents.removeValue(forKey: id)
        case SceneTable.sheet.rawValue: dialogs.removeValue(forKey: id)
        default: break
        }
      }
    }
    roots = Array(rev.children.prefix(Int(rev.header.roots)))
    for r in roots { parentMap[r] = -1 }
    for n in rev.nodes {
      nodes[n.node] = n
      if (n.flags & SceneFlag.authoredInert) != 0 {
        inertSet.insert(n.node)
      } else {
        inertSet.remove(n.node)
      }
      let off = Int(n.children_offset)
      let cnt = Int(n.children_count)
      let kids = cnt > 0 ? Array(rev.children[off..<(off + cnt)]) : []
      childMap[n.node] = kids
      for c in kids { parentMap[c] = Int64(n.node) }
    }
    for (k, v) in rev.paints { paints[k] = v }
    for c in rev.clips { clips[c.node] = c }
    for s in rev.sites { sites[s.node] = s }
    for s in rev.scroll_extents { scrollExtents[s.node] = s }
    for d in rev.dialogs { dialogs[d.node] = d }
    for (k, v) in rev.paintorders { paintorders[k] = v }
    all = subtree(roots)
    return []
  }
}
