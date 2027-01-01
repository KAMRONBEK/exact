import UIKit

// UIKit remembers tab bar membership even after a view's traits and parent change.
func insideTabList(_ scene: Snapshot?, _ id: UInt32) -> Bool {
  guard let scene else { return false }
  var parent = scene.parent(id)
  while let node = UInt32(exactly: parent) {
    if scene.role(node) == .tablist { return true }
    parent = scene.parent(node)
  }
  return false
}

struct TabReuse {
  let members: Set<UInt32>
  let moving: [UInt32]

  func canPool(_ id: UInt32) -> Bool { !members.contains(id) }

  typealias Pair = (old: UInt32, new: UInt32)

  func pairs(_ plan: [Pair], in scene: Snapshot) -> [Pair] {
    plan.filter { members.contains($0.old) == insideTabList(scene, $0.new) }
  }

  // Apps without row recycling use Void for the plan.
  func pairs(_: Void, in _: Snapshot) {}

  func changed(in scene: Snapshot) -> [UInt32] {
    moving.filter { scene.node($0) != nil && members.contains($0) != insideTabList(scene, $0) }
  }
}

@MainActor func captureTabReuse(
  _ host: SessionView, _ scene: Snapshot, _ revision: Revision, _ removed: [UInt32],
  _ generations: [UInt32], _ movedChildren: [UInt32], _ movedRoots: [UInt32]
) -> TabReuse {
  let candidates: [UInt32]
  if revision.header.whole != 0 {
    candidates = Array(host.views.keys)
  } else {
    // A container can change role without publishing its children again.
    var roots = movedChildren + movedRoots
    for row in revision.roles
    where (scene.role(row.node) == .tablist) != (SceneRole(rawValue: row.role) == .tablist) {
      roots.append(row.node)
    }
    for row in revision.removals where row.table == SceneTable.authored.rawValue {
      if let id = UInt32(exactly: row.key), scene.role(id) == .tablist { roots.append(id) }
    }
    candidates = scene.subtree(roots)
  }
  let leaving = Set(removed).union(generations)
  // A view may have been read before its label disappeared. UIKit can also report false
  // for a control or label while no assistive technology is running.
  let moving = candidates.filter { id in
    guard !leaving.contains(id), let view = host.views[id],
      !(view is UITextField), !(view is UITextView)
    else { return false }
    return view is UIControl || view is UILabel || view is UIImageView
      || scene.role(id) == .separator || view.isAccessibilityElement
  }
  // A whole revision names no removals, so every candidate is checked before it can be pooled.
  let members = leaving.union(candidates).filter {
    host.views[$0] != nil && insideTabList(scene, $0)
  }
  return TabReuse(members: members, moving: moving)
}
