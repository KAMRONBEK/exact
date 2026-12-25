import AppKit

enum SceneTable: UInt32 { case transform, effect }
struct Revision {
  var header = ExactSceneHeader()
  var transforms: [ExactSceneTransform] = []
  var effects: [ExactSceneEffect] = []
  var removals: [ExactSceneRemoval] = []
}
final class Snapshot {
  var transform = ExactSceneTransform()
  func hasTable(_ table: SceneTable) -> Bool { table == .transform }
  func node(_ id: UInt32) -> ExactSceneNode? { ExactSceneNode() }
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneTransform? { transform }
}
let macScaleKeyframes = false
struct MacScaleSample { let value: CGFloat? }
final class SceneLayerNode: NSView {
  override var isFlipped: Bool { true }
  let nodeId: UInt32 = 2
}
final class SessionView: NSView {
  override var isFlipped: Bool { true }
  var views: [UInt32: NSView] = [:]
  var layoutViewport = MacLayoutViewport()
  let placementScale: CGFloat = 1
  let textScale: CGFloat = 1
  var fades: SessionView { self }
  func scale(_ id: UInt32, at: Double = 0, resting: CGFloat) -> CGFloat? { nil }
}
func appOuterShadowCarriers(_ host: SessionView, _ id: UInt32) -> [NSView] { [] }

MainActor.assumeIsolated {
  _ = NSApplication.shared
  let host = SessionView(frame: NSMakeRect(0, 0, 160, 160))
  let list = SessionView(frame: NSMakeRect(0, 0, 160, 1200))
  let row = NSView(frame: .zero)
  let scroll = NSScrollView(frame: host.bounds)
  host.wantsLayer = true
  row.wantsLayer = true
  scroll.documentView = list
  host.addSubview(scroll)
  list.addSubview(row)
  host.views[1] = row
  _ = host.layoutViewport.changed(host)
  let snapshot = Snapshot()
  snapshot.transform.scale = 1
  snapshot.transform.transitions = 16
  snapshot.transform.layout_timing.duration = 1
  var revision = Revision()
  revision.header.whole = 1
  let reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
  @MainActor func move(from start: CGFloat, to end: CGFloat, visible: Bool) {
    row.layer!.removeAllAnimations()
    _ = placeMacView(row, NSMakeRect(0, start, 80, 40), 1, snapshot)
    let changes = MacTransitions(host, snapshot, revision)
    _ = placeMacView(row, NSMakeRect(40, end, 80, 40), 1, snapshot)
    changes.apply(host, snapshot)
    let active = row.layer!.animation(forKey: "exact.layout.position.x") != nil
    precondition(
      active == (visible && !reduced), "unexpected layout animation from \(start) to \(end)")
    precondition(row.frameRotation != 0 || row.frame.minX == 40 && row.frame.minY == end)
  }
  scroll.contentView.scroll(to: CGPoint(x: 0, y: 400))
  move(from: 20, to: 420, visible: true)
  move(from: 420, to: 800, visible: true)
  move(from: 800, to: 820, visible: false)
  scroll.contentView.scroll(to: CGPoint(x: 0, y: 800))
  precondition(
    !row.visibleRect.isEmpty && row.layer!.animation(forKey: "exact.layout.position.y") == nil)
  scroll.contentView.scroll(to: CGPoint(x: 0, y: 400))
  move(from: 380, to: 540, visible: true)
  // Neither end shows, but the way between them does.
  move(from: 20, to: 900, visible: true)
  // Turned by a quarter, the row covers 330 to 410.
  snapshot.transform.angle = 90
  move(from: 345, to: 350, visible: true)
  snapshot.transform.angle = 0

  // A row slides out from 420 to 800. Its next place decides nothing while it still shows.
  if !reduced {
    let window = NSWindow(
      contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
    window.contentView = host
    window.orderFrontRegardless()
    host.layer!.speed = 0
    for (elapsed, shows) in [(0.3, true), (0.9, false)] {
      move(from: 420, to: 800, visible: true)
      CATransaction.flush()
      host.layer!.timeOffset += elapsed
      CATransaction.flush()
      let changes = MacTransitions(host, snapshot, revision)
      _ = placeMacView(row, NSMakeRect(40, 820, 80, 40), 1, snapshot)
      changes.apply(host, snapshot)
      let slides = row.layer!.animation(forKey: "exact.layout.position.y") != nil
      precondition(slides == shows, "a slide after \(elapsed) seconds")
    }
    row.layer!.removeAllAnimations()
    host.layer!.speed = 1
    host.layer!.timeOffset = 0
  }

  // A box slides down 50 points. Its row slides up by the same amount,
  // so the row stays just below the clip throughout the change.
  let box = SceneLayerNode(frame: .zero)
  box.wantsLayer = true
  list.addSubview(box)
  let content = SessionView(frame: NSMakeRect(0, 0, 160, 350))
  box.addSubview(content)
  content.addSubview(row)
  host.views[2] = box
  @MainActor func carry(_ start: CGFloat, compensates: Bool) {
    box.layer!.removeAllAnimations()
    row.layer!.removeAllAnimations()
    _ = placeMacView(box, NSMakeRect(0, 400, 160, 350), 2, snapshot)
    _ = placeMacView(row, NSMakeRect(0, start, 80, 40), 1, snapshot)
    let changes = MacTransitions(host, snapshot, revision)
    _ = placeMacView(box, NSMakeRect(0, 450, 160, 350), 2, snapshot)
    _ = placeMacView(row, NSMakeRect(0, start - 50, 80, 40), 1, snapshot)
    changes.apply(host, snapshot)
    func offset(_ view: NSView) -> CGFloat {
      let slide = view.layer!.animation(forKey: "exact.layout.position.y") as? CABasicAnimation
      return (slide?.fromValue as? CGFloat) ?? 0
    }
    precondition(offset(box) == (reduced ? 0 : -50))
    precondition(offset(row) == (compensates && !reduced ? 50 : 0), "row carried into view")
  }
  carry(160, compensates: true)
  carry(220, compensates: false)

  // The next change places only the row, while the box is still on its way.
  if !reduced {
    host.layer!.speed = 0
    for (elapsed, shows) in [(0.1, true), (1.1, false)] {
      carry(160, compensates: true)
      CATransaction.flush()
      host.layer!.timeOffset += elapsed
      CATransaction.flush()
      revision.header.whole = 0
      var changes = MacTransitions(host, snapshot, revision)
      changes.placing(host, snapshot, 1)
      revision.header.whole = 1
      _ = placeMacView(row, NSMakeRect(0, 112, 80, 40), 1, snapshot)
      changes.apply(host, snapshot)
      let slides = row.layer!.animation(forKey: "exact.layout.position.y") != nil
      precondition(slides == shows, "a carried slide after \(elapsed) seconds")
    }
    host.layer!.speed = 1
    host.layer!.timeOffset = 0
  }
  list.addSubview(row)
  box.removeFromSuperview()
  host.views[2] = nil

  // An outer scroller exposes only the first half of the inner viewport.
  let outer = NSScrollView(frame: NSMakeRect(0, 0, 160, 80))
  let page = SessionView(frame: NSMakeRect(0, 0, 160, 400))
  host.addSubview(outer)
  outer.documentView = page
  page.addSubview(scroll)
  outer.contentView.scroll(to: .zero)
  move(from: 420, to: 430, visible: true)
  move(from: 500, to: 510, visible: false)
}
