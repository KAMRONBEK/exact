/// A pop-up whose options can come and go. AppKit drops the highlight of an open menu when its
/// items are replaced, or puts another choice under it, so new options wait until the menu closes.
final class LiveSelectView: SceneSelectView, NSMenuDelegate {
  // The generation of the control when its menu opened, until the choice has arrived.
  private var opened: UInt32?
  private var held = false

  override init(nodeId: UInt32, frame: NSRect = .zero) {
    super.init(nodeId: nodeId, frame: frame)
    popup.menu?.delegate = self
  }

  override func resetForRecycle(newId: UInt32) {
    popup.menu?.cancelTracking()
    (opened, held) = (nil, false)
    super.resetForRecycle(newId: newId)
  }

  func menuWillOpen(_: NSMenu) {
    NSObject.cancelPreviousPerformRequests(withTarget: self)
    opened = host?.snapshot?.node(nodeId)?.generation
  }

  func menuDidClose(_: NSMenu) {
    // AppKit sends the choice after this call.
    perform(#selector(settle), with: nil, afterDelay: 0, inModes: [.common])
  }

  @objc private func settle() {
    opened = nil
    guard held, let host, let snapshot = host.snapshot else { return }
    held = false
    // The options follow when a choice on its way to the worker has arrived.
    if !host.selectPicks.contains(nodeId) { updateChoices(snapshot) }
  }

  override func updateChoices(_ snapshot: Snapshot) {
    if opened == nil { super.updateChoices(snapshot) } else { held = true }
  }

  override func selectValueFromScript(_ value: String) -> Bool {
    opened == nil && super.selectValueFromScript(value)
  }

  override func accepts(_ choice: Choice) -> Bool {
    guard let opened else { return true }
    guard let snapshot = host?.snapshot, snapshot.node(nodeId)?.generation == opened
    else { return false }
    return !held
      || snapshot.children(nodeId).contains {
        option($0, snapshot).map { $0.enabled && $0.hasValue(choice.value) } ?? false
      }
  }
}
