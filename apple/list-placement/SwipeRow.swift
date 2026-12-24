import Foundation

/// The compiler places content between the groups, first action outermost.
/// The measured frames include inherited RTL and the actual button widths.
struct SwipeRow: Equatable {
  struct Button: Equatable {
    let id, generation: UInt32
    let enabled: Bool
  }
  let id, generation, content: UInt32
  let left, closed, right: CGFloat
  let leading, trailing: [Button]
  let policy: UInt32
  let rtl: Bool

  init?(_ scene: Snapshot, _ id: UInt32) {
    guard let site: ExactSceneSite = scene.row(id, .site), site.grouped_edges & 256 != 0,
      let node = scene.node(id)
    else { return nil }
    let children = scene.children(id)
    let index = Int(site.grouped_edges >> 11)
    guard children.indices.contains(index), let body = scene.node(children[index]),
      let first = children.first.flatMap(scene.node), let last = children.last.flatMap(scene.node)
    else { return nil }
    self.id = id
    generation = node.generation
    content = children[index]
    policy = site.grouped_edges
    rtl = first.frame.midX > last.frame.midX
    left = min(first.frame.minX, last.frame.minX)
    closed = body.frame.minX
    right = max(first.frame.maxX, last.frame.maxX) - node.frame.width
    func button(_ key: UInt32) -> Button? {
      guard let n = scene.node(key) else { return nil }
      return Button(
        id: key, generation: n.generation,
        enabled: scene.acceptsTarget(key, generation: n.generation))
    }
    leading = children.prefix(index).compactMap(button)
    trailing = children.dropFirst(index + 1).reversed().compactMap(button)
  }

  func accepts(_ button: Button, in scene: Snapshot) -> Bool {
    guard let current = SwipeRow(scene, id), current.generation == generation,
      current.content == content, !scene.inert(id)
    else { return false }
    return current.leading.contains(button) || current.trailing.contains(button)
  }

  func release(from start: CGFloat, travel: CGFloat, width: CGFloat) -> (x: CGFloat, press: UInt32?)
  {
    let distance = start - closed + travel
    let leadingEdge = (distance < 0) != rtl
    let actions = leadingEdge ? leading : trailing
    let target = distance < 0 ? left : right
    guard width > 0, (target - closed) * distance > 0, actions.contains(where: { $0.enabled }),
      abs(distance) >= min(48, abs(target - closed) / 2)
    else { return (closed, nil) }
    if policy & (leadingEdge ? 512 : 1024) != 0, let first = actions.first, first.enabled,
      abs(travel) >= max(width / 2, abs(target - closed)), travel * distance > 0
    {
      return (closed, first.id)
    }
    return (target, nil)
  }
}
