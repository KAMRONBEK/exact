// An effect can change a whole toolbar's eligibility without changing any of its controls.
func changedToolbarEntries(_ scene: Snapshot, _ revision: Revision) -> [UInt32] {
  guard revision.header.whole == 0 else { return [] }
  func blocks(_ effect: ExactSceneEffect?) -> Bool {
    guard let effect else { return false }
    return effect.opacity <= 0.01 || effect.interactive == 0
  }
  var roots: [UInt32] = []
  for effect in revision.effects where blocks(scene.row(effect.node, .effect)) != blocks(effect) {
    roots.append(effect.node)
  }
  for removal in revision.removals where removal.table == SceneTable.effect.rawValue {
    if let id = UInt32(exactly: removal.key), blocks(scene.row(id, .effect)) {
      roots.append(id)
    }
  }
  guard !roots.isEmpty else { return [] }
  return scene.subtree(roots).filter { scene.role($0) == .toolbar }
}
