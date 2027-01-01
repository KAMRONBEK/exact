import Foundation
import ObjectiveC

#if DEVELOPMENT
  /// The groups that a warning names, each with the generation of its node.
  private final class SegmentWarnings {
    static let key = unsafeBitCast(SegmentWarnings.self, to: UnsafeRawPointer.self)
    var active: [UInt32: UInt32] = [:]
  }

  extension Snapshot {
    /// Warns once when a group that requires a segmented control shows separate buttons, and again
    /// after the buttons were joined.
    func reportSegments(_ id: UInt32, joined: Bool) {
      let known = objc_getAssociatedObject(self, SegmentWarnings.key) as? SegmentWarnings
      guard !joined, let mounted = node(id), role(id) == .radiogroup,
        let message = segmentFallback(id)
      else {
        known?.active[id] = nil
        return
      }
      guard known?.active[id] != mounted.generation else { return }
      let warnings = known ?? SegmentWarnings()
      if known == nil {
        objc_setAssociatedObject(
          self, SegmentWarnings.key, warnings, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      }
      warnings.active = warnings.active.filter { node($0.key)?.generation == $0.value }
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
  }
#endif
