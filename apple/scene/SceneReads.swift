import Foundation

final class Revision: SceneRevision {
  let raw: UnsafeMutableRawPointer
  var header: ExactSceneHeader { exact_revision_header(raw).pointee }
  var tableMask: UInt64 { sceneTableMask(exact_revision_header(raw).pointee.tables) }
  init(_ raw: UnsafeMutableRawPointer) { self.raw = raw }
  #if CANVAS
    private var combined: CanvasFrame?
    convenience init(_ frame: CanvasFrame) {
      self.init(frame.scene)
      combined = frame
    }
    deinit { if combined == nil { exact_revision_release(raw) } }
  #else
    deinit { exact_revision_release(raw) }
  #endif
  func rows(_ array: SceneArray, _ count: inout Int) -> UnsafeRawPointer? {
    exact_revision_rows(raw, array.rawValue, &count)
  }
}
#if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
  struct ShownTarget {
    var target: ExactSceneTarget
    let authority: ShownAuthority
  }

  final class ShownAuthority {
    let raw: OpaquePointer
    init(_ raw: OpaquePointer) { self.raw = raw }
    deinit { exact_shown_identity_release(raw) }
    #if HREFS || ALERTS || CANVAS_FIELD_EVENTS
      func same(as other: ShownAuthority) -> Bool {
        exact_shown_identity_same(raw, other.raw)
      }
    #endif
  }
#endif

// Borrow the C slice only until the next snapshot mutation. Callers return owned values.
@inline(__always)
private func slice<T>(_ get: (UnsafeMutablePointer<Int>) -> UnsafePointer<T>?)
  -> UnsafeBufferPointer<T>
{
  var count = 0
  let bytes = get(&count)
  return UnsafeBufferPointer(start: bytes, count: bytes == nil ? 0 : count)
}

func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  String(decoding: slice(read), as: UTF8.self)
}

final class Snapshot {
  #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
    var authority: ShownAuthority?
    func shown(_ target: ExactSceneTarget) -> ShownTarget? {
      authority.map { ShownTarget(target: target, authority: $0) }
    }
  #endif
  let raw = exact_snapshot_create()!
  deinit { exact_snapshot_free(raw) }

  #if os(macOS)
    var hiddenRoots = Set<UInt32>()
    var seenTables: UInt64 = ~0
    @inline(__always) func hasTable(_ table: SceneTable) -> Bool {
      seenTables & (1 << min(table.rawValue, 63)) != 0
    }

    @inline(__always) func withChildren<R>(_ id: UInt32, _ body: (UnsafeBufferPointer<UInt32>) -> R)
      -> R
    {
      body(slice { exact_snapshot_children(raw, id, $0) })
    }
  #endif
  #if SNAP || os(macOS)
    private(set) var snapAreas = SnapAreas()
  #endif

  private func finishApplying(_ revision: Revision, accepted: Bool) throws {
    guard accepted else {
      throw NSError(domain: stringBytes { exact_snapshot_error(raw, $0) }, code: 1)
    }
    #if DEVELOPMENT
      if let warnings = segmentWarnings {
        if revision.header.whole != 0 {
          warnings.active = warnings.active.filter { node($0.key)?.generation == $0.value }
        } else {
          for row in revision.removals where row.table == SceneTable.node.rawValue {
            warnings.active[UInt32(truncatingIfNeeded: row.key)] = nil
          }
        }
      }
    #endif
    #if SNAP || os(macOS)
      snapAreas.apply(revision)
    #endif
  }

  func applyRows(_ revision: Revision) throws {
    try finishApplying(revision, accepted: exact_snapshot_apply(raw, revision.raw))
  }

  #if DEVELOPMENT && COLOUR_SCOPES
    func applyMeasuring(_ revision: Revision, _ work: inout [Int]) throws {
      try finishApplying(
        revision, accepted: exact_snapshot_apply_measured(raw, revision.raw, &work))
    }
  #endif
  var header: ExactSceneHeader { exact_snapshot_header(raw).pointee }
  var order: [UInt32] {
    Array(slice { exact_snapshot_order(raw, $0) })
  }
  var hasModal: Bool { exact_snapshot_has_modal(raw) }
  func scrollExtent(_ id: UInt32, inset: CGFloat = 0) -> CGSize {
    var (w, h): (Float, Float) = (0, 0)
    #if SCROLL && BOX_PAINT
      exact_snapshot_scroll_extent_inset(raw, id, Float(inset), &w, &h)
    #else
      exact_snapshot_scroll_extent(raw, id, &w, &h)
    #endif
    return CGSize(width: CGFloat(w), height: CGFloat(h))
  }
  var all: [UInt32] {
    Array(slice { exact_snapshot_all(raw, $0) })
  }
  /// A node's place in the scene's order; nil for a node the scene does not show.
  func place(_ id: UInt32) -> Int? {
    let place = exact_snapshot_place(raw, id)
    return place < 0 ? nil : Int(place)
  }
  var entries: [ExactSceneEntry] {
    Array(slice { exact_snapshot_entries(raw, $0) })
  }
  func node<T: BinaryInteger>(_ id: T) -> ExactSceneNode? {
    guard let id = UInt32(exactly: id) else { return nil }
    return exact_snapshot_node(raw, id)?.pointee
  }
  func parent<T: BinaryInteger>(_ id: T) -> Int64 {
    guard let id = UInt32(exactly: id) else { return -1 }
    return exact_snapshot_parent(raw, id)
  }
  func firstChild(_ id: UInt32, only: Bool = false) -> UInt32? {
    let children = slice { exact_snapshot_children(raw, id, $0) }
    return only && children.count != 1 ? nil : children.first
  }
  func childCount(_ id: UInt32) -> Int {
    slice { exact_snapshot_children(raw, id, $0) }.count
  }
  func children(_ id: UInt32) -> [UInt32] {
    Array(slice { exact_snapshot_children(raw, id, $0) })
  }
  func subtree(_ roots: [UInt32]) -> [UInt32] {
    var (stack, seen, result) = (Array(roots.reversed()), Set<UInt32>(), [UInt32]())
    while let id = stack.popLast() {
      if node(id) != nil && seen.insert(id).inserted {
        result.append(id)
        stack.append(contentsOf: children(id).reversed())
      }
    }
    return result
  }
  func text(_ id: UInt32) -> String { stringBytes { exact_snapshot_text(raw, id, $0) } }
  func name(_ id: UInt32) -> String { stringBytes { exact_snapshot_name(raw, id, $0) } }
  /// An option's label row holds its value and, after a NUL, its accessible name. Without the row
  /// the text is the value.
  func option(_ id: UInt32) -> (value: String, name: String?) {
    guard (row(id, .label) as ExactSceneLabel?) != nil else { return (text(id), nil) }
    let parts = name(id).split(separator: "\0", maxSplits: 1, omittingEmptySubsequences: false)
    return (String(parts[0]), parts.count > 1 ? String(parts[1]) : nil)
  }
  func role(_ id: UInt32) -> SceneRole {
    SceneRole(rawValue: exact_snapshot_role(raw, id)) ?? .none
  }
  #if DEVELOPMENT
    private final class SegmentWarnings {
      static let key = unsafeBitCast(SegmentWarnings.self, to: UnsafeRawPointer.self)
      var active: [UInt32: UInt32] = [:]
    }

    private var segmentWarnings: SegmentWarnings? {
      objc_getAssociatedObject(self, SegmentWarnings.key) as? SegmentWarnings
    }

    func reportSegments(_ id: UInt32, joined: Bool) {
      guard !joined, let mounted = node(id), role(id) == .radiogroup,
        let message = segmentFallback(id)
      else {
        segmentWarnings?.active[id] = nil
        return
      }
      let warnings: SegmentWarnings
      if let current = segmentWarnings {
        warnings = current
      } else {
        warnings = SegmentWarnings()
        objc_setAssociatedObject(
          self, SegmentWarnings.key, warnings, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      }
      guard warnings.active[id] != mounted.generation else { return }
      warnings.active[id] = mounted.generation
      FileHandle.standardError.write(Data(message.utf8))
    }

    func segmentFallback(_ id: UInt32) -> String? {
      guard let site: ExactSceneSite = row(id, .site),
        site.grouped_edges & (256 | 1 << 16) == 1 << 16
      else { return nil }
      let label = name(id)
      let group = label.isEmpty ? "node \(id)" : label
      return "Exact warning: \(group) requires segmented-control but shows separate buttons. "
        + "Check the selection, labels, control sizes and adjacent frames, or remove requires.\n"
    }
  #endif

  func inert(_ id: UInt32) -> Bool { exact_snapshot_inert(raw, id) }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    exact_snapshot_accepts_target(raw, id, generation)
  }
  func font(_ id: UInt32) -> Float? { exact_snapshot_font(raw, id)?.pointee.size }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    #if os(macOS)
      guard hasTable(table) else { return nil }
    #endif
    return exact_snapshot_row(raw, table.rawValue, UInt64(id))?.assumingMemoryBound(to: T.self)
      .pointee
  }

  #if APPEARANCE || os(macOS)
    var liveTables: UInt64 { sceneLiveTables(exact_snapshot_header(raw)) }
    func baseTier(_ n: ExactSceneNode, _ tables: UInt64) -> SceneTier {
      n.tier(activeTables: tables) { exact_snapshot_row(raw, $0.rawValue, UInt64(n.node)) }
    }
  #endif
}
