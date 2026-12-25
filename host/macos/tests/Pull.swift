final class TestAction: NSView {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
  var pressed = false
  var onPress: (() -> Void)?
  override func mouseDown(with event: NSEvent) { pressed = true }
  override func mouseUp(with event: NSEvent) {
    if pressed && bounds.contains(convert(event.locationInWindow, from: nil)) { onPress?() }
    pressed = false
  }
}

struct ExactSceneTarget {
  let revision: UInt64, node: UInt32, generation: UInt32
}
enum SceneNativeEvent: UInt32 {
  case hoverenter = 7
  case hoverleave = 8
  case refresh = 28
}
struct HoverEffect { var interactive: UInt32 = 1 }
func snapshotEffectRow(_ s: Snapshot, _ id: UInt32) -> HoverEffect? { nil }
@MainActor func macScrollDocumentNode(_ v: NSView) -> UInt32? {
  (v as? FlippedDocumentView)?.scrollOwner?.nodeId
}
@MainActor func macScrollDocumentContainer(_ view: NSView) -> NSView? {
  (view as? SceneScrollView)?.flippedDoc
}
func macHoverControlNode(_ view: NSView) -> UInt32? { nil }
func macReadingOrder(_: SessionView?, _ sorted: [NSAccessibilityElementProtocol]?)
  -> [NSAccessibilityElementProtocol]?
{ sorted }
@MainActor func macScrollIsLive(_ v: NSView) -> Bool {
  (v as? SceneScrollView)?.isLiveScrolling == true
}
enum SceneTable { case paint, scrollplacement, chrome, refresh, site }
struct ExactSceneRefresh { let flags: UInt32 }

extension SessionView {
  var retired: Bool { false }
}

@MainActor func postAppNativeEvent(
  _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ kind: UInt32, _ value: String,
  _ scene: Snapshot
) -> Bool {
  guard kind == SceneNativeEvent.refresh.rawValue else { return false }
  let host = Unmanaged<SessionView>.fromOpaque(session).takeUnretainedValue()
  precondition(scene === host.snapshot && target.revision == scene.header.revision)
  precondition(target.node == 55 && target.generation == scene.generation)
  precondition(kind == SceneNativeEvent.refresh.rawValue && value.isEmpty)
  host.changes.append(1)
  return true
}

@MainActor func checkRowGestures(in root: NSView) {
  let host = SessionView()
  let snapshot = host.snapshot!
  let scroll = SceneScrollView(nodeId: 55, frame: NSRect(x: 0, y: 0, width: 200, height: 100))
  root.addSubview(scroll)
  defer { scroll.removeFromSuperview() }
  scroll.host = host
  host.views[55] = scroll
  scroll.updateExtent(CGSize(width: 200, height: 500))
  root.layoutSubtreeIfNeeded()
  func publish(_ flags: UInt32) {
    snapshot.refresh = ExactSceneRefresh(flags: flags)
    MacRefreshControl.sync(scroll, 55, snapshot)
  }
  func wheel(
    _ phase: CGScrollPhase, _ y: Int32 = 0, x: Int32 = 0, on target: SceneScrollView? = nil
  ) {
    let raw = CGEvent(
      scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
      wheel1: y, wheel2: x, wheel3: 0)!
    raw.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(phase.rawValue))
    (target ?? scroll).scrollWheel(with: NSEvent(cgEvent: raw)!)
  }
  publish(2)
  wheel(.began, 4)
  wheel(.ended)
  wheel(.began, 100)
  wheel(.cancelled)
  wheel(.began, 100, x: 200)
  wheel(.ended)
  wheel(.began, 100)
  snapshot.generation += 1
  wheel(.ended)
  publish(3)
  wheel(.began, 100)
  wheel(.ended)
  precondition(host.changes.isEmpty)
  publish(2)
  wheel(.began)
  wheel(.changed, 40)
  wheel(.changed, 40)
  wheel(.ended)
  wheel(.ended)
  precondition(host.changes == [1])
  publish(0)
  precondition(scroll.pull == nil)

  scroll.resetForRecycle(oldId: 55, newId: 56, host: host)
  let window = NSWindow(
    contentRect: NSRect(x: 80, y: 80, width: 480, height: 320),
    styleMask: [.titled], backing: .buffered, defer: false)
  let sheet = NSView(frame: window.contentView!.bounds)
  window.contentView = sheet
  window.makeKeyAndOrderFront(nil)
  defer { window.orderOut(nil) }
  scroll.frame.origin = CGPoint(x: 80, y: 80)
  sheet.addSubview(scroll)
  let title = NSTextField(labelWithString: "Word")
  let subtitle = NSTextField(labelWithString: "Definition")
  let button = TestAction()
  button.onPress = { [weak host] in _ = host?.performAccessiblePress(59) }
  button.setAccessibilityElement(true)
  button.setAccessibilityRole(.button)
  button.setAccessibilityLabel("Delete")
  for view in [title, subtitle, button] { scroll.flippedDoc.addSubview(view) }
  host.views = [56: scroll, 59: button]
  host.testWindow = window
  let away = TestAction(frame: NSRect(x: 300, y: 80, width: 80, height: 80))
  sheet.addSubview(away)
  func click(_ point: CGPoint, drag: Bool = false) {
    let time = ProcessInfo.processInfo.systemUptime
    func send(_ type: NSEvent.EventType, _ dt: TimeInterval, _ location: CGPoint) {
      let event = NSEvent.mouseEvent(
        with: type, location: location, modifierFlags: [], timestamp: time + dt,
        windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 0)!
      window.sendEvent(event)
    }
    send(.leftMouseDown, 0, point)
    let end = drag ? CGPoint(x: point.x - 80, y: point.y) : point
    if drag { send(.leftMouseDragged, 0.45, end) }
    send(.leftMouseUp, 0.65, end)
    var delivered = false
    DispatchQueue.main.async { delivered = true }
    let deadline = Date().addingTimeInterval(3)
    while !delivered && RunLoop.main.run(mode: .default, before: deadline) {}
    precondition(delivered)
  }
  snapshot.childIds[56] = [57, 58, 59, 60]
  snapshot.frames[56] = scroll.bounds
  for sign: Int32 in [1, -1] {
    host.changes = []
    for (i, item) in [(0, 50), (50, 200), (250, 55), (305, 65)].enumerated() {
      let x = sign == 1 ? item.0 : 200 - item.0 - item.1
      snapshot.frames[57 + UInt32(i)] = CGRect(x: x, y: 0, width: item.1, height: 100)
    }
    button.frame = snapshot.frames[59]!
    title.frame = snapshot.frames[58]!
    subtitle.frame = snapshot.frames[58]!
    scroll.updateExtent(CGSize(width: 370, height: 100))
    let closed: CGFloat = sign == 1 ? 50 : 120
    func projected() -> [NSAccessibilityCustomAction] {
      MacSwipe.applyAccessibility(host, snapshot, [56])
      let children = scroll.flippedDoc.accessibilityChildren() ?? []
      precondition(children.count == 2 && !children.contains { $0 as? NSView === button })
      let actions = title.cell!.accessibilityCustomActions()!
      precondition(subtitle.cell!.accessibilityCustomActions()?.map(\.name) == actions.map(\.name))
      return actions
    }
    let actions = projected()
    precondition(actions.map(\.name) == ["Pin", "Reset", "Delete"])
    precondition(scroll.contentView.scrollPosition.x == closed)
    wheel(.began, x: 160 * sign)
    wheel(.cancelled)
    precondition(scroll.contentView.scrollPosition.x == closed && host.changes.isEmpty)
    wheel(.began, x: 160 * sign)
    snapshot.generation += 1
    precondition(actions[2].handler?() == false)
    wheel(.ended)
    precondition(scroll.contentView.scrollPosition.x == closed && host.changes.isEmpty)
    scroll.updateExtent(CGSize(width: 370, height: 100))
    wheel(.began, x: 160 * sign)
    wheel(.ended)
    precondition(scroll.contentView.scrollPosition.x == closed && host.changes == [57])
    wheel(.began, x: -160 * sign)
    wheel(.ended)
    precondition(scroll.contentView.scrollPosition.x == (sign == 1 ? 170 : 0))
    precondition(host.changes == [57])
    let point = button.convert(CGPoint(x: 20, y: 40), to: nil)
    click(away.convert(CGPoint(x: 20, y: 20), to: nil))
    precondition(scroll.contentView.scrollPosition.x == closed, "click away inside the sheet")
    wheel(.began, x: -160 * sign)
    wheel(.ended)
    click(point, drag: true)
    precondition(host.changes == [57] && scroll.contentView.scrollPosition.x != closed)
    click(point)
    precondition(host.changes == [57, 59] && scroll.contentView.scrollPosition.x == closed)
    precondition(sheet.gestureRecognizers.isEmpty)
    snapshot.groupInert = true
    updateAppScrollExtent(scroll, .zero, extentDirty: false)
    precondition(projected().isEmpty)
    snapshot.groupInert = false
    if MacSwipe.needsPlacement(scroll) {
      updateAppScrollExtent(scroll, .zero, extentDirty: false)
      MacSwipe.applyAccessibility(host, snapshot, [56])
    }
    let held = title.cell!.accessibilityCustomActions()!
    precondition(held.count == 3)
    wheel(.began, x: -160 * sign)
    wheel(.ended)
    snapshot.pin.enabled = false
    updateAppScrollExtent(scroll, .zero, extentDirty: false)
    precondition(projected().map(\.name) == ["Reset", "Delete"])
    precondition(scroll.contentView.scrollPosition.x != closed)
    precondition(held[0].handler?() == false && held[2].handler?() == true)
    snapshot.pin.enabled = true
    updateAppScrollExtent(scroll, .zero, extentDirty: false)
    snapshot.pin.name = "Unpin"
    updateAppScrollExtent(scroll, .zero, extentDirty: false)
    let renamed = projected()
    precondition(renamed.first?.name == "Unpin" && renamed[1].handler?() == true)
    precondition(host.changes == [57, 59, 59, 60] && scroll.contentView.scrollPosition.x == closed)
    snapshot.pin.name = "Pin"
    scroll.swipe.reset(scroll)
    precondition(title.cell!.accessibilityCustomActions() == nil)
    let box = SceneBoxView(frame: title.frame)
    box.setAccessibilityRole(.group)
    box.setAccessibilityElement(true)
    scroll.flippedDoc.addSubview(box)
    box.addSubview(title)
    box.addSubview(subtitle)
    host.views[58] = box
    scroll.updateExtent(CGSize(width: 370, height: 100))
    MacSwipe.applyAccessibility(host, snapshot, [56])
    let names = ["Pin", "Reset", "Delete"]
    precondition(box.accessibilityCustomActions()?.map(\.name) == names)
    precondition(title.cell!.accessibilityCustomActions()?.map(\.name) == names)
    precondition(subtitle.cell!.accessibilityCustomActions()?.map(\.name) == names)
    wheel(.began, x: -160 * sign)
    wheel(.ended)
    precondition(scroll.contentView.scrollPosition.x != closed)
    let panel = NSWindow(
      contentRect: window.frame, styleMask: [.titled], backing: .buffered, defer: false)
    let second = SceneScrollView(nodeId: 61, frame: scroll.frame)
    host.views[61] = second
    second.host = host
    panel.contentView!.addSubview(second)
    window.beginSheet(panel)
    host.testWindow = panel
    snapshot.frames[61] = scroll.bounds
    snapshot.childIds[61] = snapshot.childIds[56]
    second.updateExtent(CGSize(width: 370, height: 100))
    wheel(.began, x: -160 * sign, on: second)
    wheel(.ended, on: second)
    precondition(scroll.contentView.scrollPosition.x == closed && sheet.gestureRecognizers.isEmpty)
    precondition(second.contentView.scrollPosition.x != closed)
    second.swipe.reset(second)
    precondition(panel.contentView!.gestureRecognizers.isEmpty)
    window.endSheet(panel)
    host.testWindow = window
    scroll.swipe.reset(scroll)
    precondition(subtitle.cell!.accessibilityCustomActions() == nil)
    for label in [title, subtitle] { scroll.flippedDoc.addSubview(label) }
    box.removeFromSuperview()
    host.views[58] = nil
  }
}

struct ExactSceneSite {
  let grouped_edges: UInt32 = 256 | 512 | (1 << 11)
}
extension Snapshot {
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .site && (id == 56 || id == 61) { return ExactSceneSite() as? T }
    if table == .refresh { return refresh as? T }
    if table == .chrome { return ExactSceneChrome(scroll: 8) as? T }
    guard table == .scrollplacement, let held = placements[id], held.generation == generation
    else { return nil }
    return held.row as? T
  }
  func name(_ id: UInt32) -> String { [57: pin.name, 59: "Delete", 60: "Reset"][id] ?? "" }
  func inert(_ id: UInt32) -> Bool { groupInert }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    !groupInert && generation == self.generation && (id != 57 || pin.enabled)
  }
}
extension SessionView {
  var pointerRoot: NSView { testWindow?.contentView ?? self }
  func performAccessiblePress(_ id: UInt32) -> Bool {
    changes.append(Double(id))
    return true
  }
}
