import AppKit

final class MacSearchScopes: NSSegmentedControl, MacFormControl {
  private weak var host: SessionView?
  private(set) var nodeId: UInt32 = 0
  private var generation: UInt32 = 0

  func resetForRecycle(newId: UInt32) {
    nodeId = newId
    host = nil
  }

  func configure(
    _ host: SessionView, _ id: UInt32, _ scene: Snapshot, _ disabled: Bool, _ label: String,
    _ testId: String?
  ) {
    self.host = host
    nodeId = id
    generation = scene.node(id)?.generation ?? 0
    let (titles, selected) = scene.searchOptions(id)
    if segmentCount != titles.count { segmentCount = titles.count }
    for (index, title) in titles.enumerated() {
      setLabel(title, forSegment: index)
    }
    selectedSegment = selected
    setAccessibilityLabel(label)
    setAccessibilityIdentifier(testId ?? "")
    isEnabled = !disabled
    target = self
    action = #selector(choose)
  }

  @objc private func choose() {
    guard let host, let scene = host.snapshot else { return }
    let choice = scene.searchChoice(nodeId, generation, selectedSegment) { selectedSegment = $0 }
    guard let value = choice, isEnabled, let window, window === macInputWindow(host),
      let session = host.session
    else { return }
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: nodeId, generation: generation)
    if postAppText(session, target, value, scene) { host.take() }
  }
}
