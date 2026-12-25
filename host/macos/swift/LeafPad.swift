/// Text, pictures and drawings let clicks through. One with a hover or pointer handler
/// holds a clear box of its own size that listens for it.
@MainActor func syncMacLeafPad(
  _ view: NSView, _ snapshot: Snapshot, _ id: UInt32, _ node: ExactSceneNode
) {
  guard let leaf = view as? SceneIdentifiedView, !(leaf is SceneBoxView) else { return }
  let hovers = node.flags & SceneFlag.nativeHover != 0
  let pointer: ExactScenePointerTarget? = snapshot.row(id, .pointertarget)
  let transform: ExactSceneTransform? = snapshot.row(id, .transform)
  guard hovers || pointer != nil || (transform?.touch_action ?? 0) & 4 != 0 else {
    leaf.pad?.removeFromSuperview()
    leaf.pad = nil
    return
  }
  let pad = leaf.pad as? SceneBoxView ?? SceneBoxView(nodeId: id, frame: leaf.bounds)
  if leaf.pad == nil {
    (pad.axHidden, pad.translatesAutoresizingMaskIntoConstraints) = (true, true)
    pad.autoresizingMask = [.width, .height]
    leaf.addSubview(pad)
    leaf.pad = pad
  }
  (pad.nodeId, pad.listensHover) = (id, hovers)
  pad.isDisabled = node.flags & SceneFlag.disabled != 0 || snapshot.inert(id)
  pad.pointerEventsNone = snapshotEffectRow(snapshot, id)?.interactive == 0
  applyMacPointerTarget(pad, snapshot, id)
}
