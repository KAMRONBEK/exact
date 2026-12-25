// An offscreen window has no mouse location. Deliver the wheel over the document.
private final class Turn: NSEvent {
  weak var receiver: NSWindow?
  var point = CGPoint.zero
  override var window: NSWindow? { receiver }
  override var locationInWindow: NSPoint { point }
  override var type: NSEvent.EventType { .scrollWheel }
  override var scrollingDeltaY: CGFloat { -5 }
  override var scrollingDeltaX: CGFloat { 0 }
  override var hasPreciseScrollingDeltas: Bool { false }
  override var phase: NSEvent.Phase { [] }
  override var momentumPhase: NSEvent.Phase { [] }
  override var modifierFlags: NSEvent.ModifierFlags { [] }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let host = sessionView, let window else { fatalError("missing window") }
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func report() -> String? { id("report").flatMap { host.snapshot?.text($0) } }
    func until(_ done: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while true {
        window.layoutIfNeeded()
        if done() { return }
        if Date() >= deadline { fatalError("wheel report: \(report() ?? "missing")") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until { report() != nil && id("rows") != nil }
    let rows = host.views[id("rows")!] as! SceneScrollView
    let event = Turn()
    event.receiver = window
    event.point = rows.convert(CGPoint(x: rows.bounds.midX, y: rows.bounds.midY), to: nil)
    precondition(!MacWheelInput().route(host, event, window))
    let raw = CGEvent(
      scrollWheelEvent2Source: nil, units: .line, wheelCount: 1, wheel1: -5, wheel2: 0, wheel3: 0)!
    raw.flags = []
    raw.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1, value: -5)
    rows.scrollWheel(with: NSEvent(cgEvent: raw)!)
    until { report() == "deltaY 200, deltaMode 0, scrollTop 200" }
    precondition(rows.contentView.scrollPosition.y == 200)
  }
}
