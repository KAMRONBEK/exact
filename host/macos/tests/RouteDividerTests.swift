import AppKit

let macRouteDividers: [UInt32: (CGFloat, CGFloat, CGFloat)] = [
  1: (440, 390, 610), 3: (300, 220, 420),
]

struct Snapshot {
  struct Entry {
    var outlet: UInt32 = 0, modal_group = 0, column = 0, node: UInt32 = 1, route: UInt32 = 1
  }
  var entries = [Entry(), Entry(column: 1, node: 2, route: 2)]
  var visible: Set<UInt32> = [1, 2]
  func inert(_ node: UInt32) -> Bool { false }
}

@MainActor func macSetSplitWidth(_ host: SessionView, _ route: UInt32, _ width: UInt32) -> Int32 {
  if host.queueFull { return -2 }
  precondition(route == 1)
  host.views[1]?.setFrameSize(NSSize(width: Int(width), height: 16))
  return 1
}

@MainActor func appOpenDialogsCount(_ host: SessionView) -> Int { host.dialogs }

final class SessionView: NSView {
  var dialogs = 0
  override var acceptsFirstResponder: Bool { true }
  func restoreRootResponder() {
    if let window, window.firstResponder === window { window.makeFirstResponder(self) }
  }
  var session: SessionView? { self }
  var routeRoots = Snapshot()
  let routeDividers = AppRouteDividers()
  var queueFull = false
  var keyViewLoopDirty = true
  var outlet = CGRect(x: 0, y: 0, width: 1200, height: 600)
  let views: [UInt32: NSView] = [1: NSView(), 2: NSView()]

  func placement(_ id: UInt32, in snapshot: Snapshot) -> (parent: NSView, frame: CGRect) {
    (self, outlet)
  }
  let article = NSTextField(wrappingLabelWithString: String(repeating: "An article. ", count: 60))

  func take() {
    let x = views[1]!.frame.width
    let width = bounds.width - x
    let size = article.sizeThatFits(NSSize(width: width, height: 600))
    article.frame = NSRect(x: x, y: 0, width: width, height: size.height)
    routeDividers.sync(self, routeRoots)
  }
}

@main
struct RouteDividerTests {
  @MainActor static func main() {
    _ = NSApplication.shared
    let frame = NSRect(x: 0, y: 0, width: 1200, height: 600)
    let window = NSWindow(contentRect: frame, styleMask: .titled, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    defer { window.close() }
    let host = SessionView(frame: frame)
    host.userInterfaceLayoutDirection = .leftToRight
    window.contentView = host
    host.addSubview(host.views[1]!)
    host.addSubview(host.article)
    _ = macSetSplitWidth(host, 1, 440)
    host.take()
    guard let divider = host.hitTest(NSPoint(x: 440, y: 200)) as? MacDividers else {
      preconditionFailure("The divider must reach below the library link")
    }
    func mouse(_ type: NSEvent.EventType, _ x: CGFloat, clicks: Int = 1) {
      let event = NSEvent.mouseEvent(
        with: type, location: host.convert(NSPoint(x: x, y: 200), to: nil),
        modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil,
        eventNumber: 1, clickCount: clicks, pressure: 1)!
      switch type {
      case .leftMouseDown:
        precondition(host.hitTest(event.locationInWindow) === divider)
        divider.mouseDown(with: event)
      case .leftMouseDragged: divider.mouseDragged(with: event)
      default: divider.mouseUp(with: event)
      }
    }
    func check(_ width: CGFloat) {
      precondition(
        divider.frame.midX == width && host.article.frame.width == 1200 - width,
        "expected \(width) got \(divider.frame) \(host.article.frame)")
      precondition(divider.accessibilityValue() as? CGFloat == width)
    }
    precondition(divider.accessibilityRole() == .splitter)
    precondition(macRouteDividerCursor(divider) === NSCursor.resizeLeftRight)
    precondition(macRouteDividerCursor(host.article) == nil)
    precondition(divider.accessibilityMinValue() as? CGFloat == 390)
    precondition(divider.accessibilityMaxValue() as? CGFloat == 610)
    check(440)
    var stops = [NSView]()
    host.routeDividers.appendStops(to: &stops, in: window)
    precondition(stops == [divider])
    host.nextKeyView = stops.first
    window.selectKeyView(following: host)
    precondition(window.firstResponder === divider)
    mouse(.leftMouseDown, 440)
    mouse(.leftMouseDragged, 200)
    check(390)
    let wide = host.article.frame.height
    mouse(.leftMouseDragged, 900)
    check(610)
    precondition(host.article.frame.height > wide)
    mouse(.leftMouseUp, 900)
    precondition(window.firstResponder === divider)
    func press(_ code: UInt16, _ flags: NSEvent.ModifierFlags = []) {
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: 1, windowNumber: window.windowNumber, context: nil, characters: "",
        charactersIgnoringModifiers: "", isARepeat: false, keyCode: code)!
      window.firstResponder?.keyDown(with: event)
    }
    press(123, .command)
    check(610)
    for code: UInt16 in [123, 124] {
      press(code)
      check(code == 123 ? 594 : 610)
    }
    mouse(.leftMouseDown, 610, clicks: 2)
    mouse(.leftMouseDragged, 609, clicks: 2)
    check(440)
    host.setBoundsSize(NSSize(width: 960, height: 480))
    mouse(.leftMouseDown, 440)
    mouse(.leftMouseDragged, 500)
    precondition(divider.accessibilityValue() as? CGFloat == 500, "125% zoom")
    host.setBoundsSize(frame.size)
    mouse(.leftMouseDown, 500, clicks: 2)
    let overlay = NSButton(frame: NSRect(x: 400, y: 160, width: 80, height: 80))
    host.addSubview(overlay)
    host.take()
    precondition(host.hitTest(NSPoint(x: 440, y: 200)) === overlay)
    overlay.removeFromSuperview()
    mouse(.leftMouseDown, 440)
    host.queueFull = true
    mouse(.leftMouseDragged, 480)
    mouse(.leftMouseDragged, 530)
    mouse(.leftMouseUp, 530)
    check(440)
    host.queueFull = false
    host.routeDividers.retry()
    precondition(host.views[1]?.frame.width == 530)
    host.take()
    check(530)
    mouse(.leftMouseDown, 530, clicks: 2)
    host.outlet.size = CGSize(width: 720, height: 430)
    host.take()
    precondition(divider.accessibilityMaxValue() as? CGFloat == 480, "outlet width")
    precondition(divider.frame.maxY == 430, "outlet height")
    host.outlet.size.width = 1000
    host.routeRoots.entries[1].route = 3
    host.routeRoots.entries.append(.init(column: 2, node: 3, route: 4))
    host.routeRoots.visible.insert(3)
    let inner = host.views[2]!
    inner.frame = CGRect(x: 440, y: 0, width: 300, height: 430)
    host.addSubview(inner)
    host.take()
    precondition(divider.accessibilityMaxValue() as? CGFloat == 540, "inner minimum")
    let second = host.hitTest(NSPoint(x: 740, y: 200)) as? MacDividers
    precondition(second?.accessibilityMaxValue() as? CGFloat == 320, "outer width")
    precondition(window.makeFirstResponder(divider))
    host.dialogs = 1
    host.take()
    precondition(divider.superview == nil && second?.superview == nil)
    precondition(window.firstResponder === host)
    host.dialogs = 0
    host.routeRoots.entries[0].route = 2
    host.take()
    precondition(!(host.hitTest(NSPoint(x: 440, y: 200)) is MacDividers))
    host.routeRoots = Snapshot()
    host.outlet.size.width = 1200
    for direction in [NSUserInterfaceLayoutDirection.leftToRight, .rightToLeft] {
      host.userInterfaceLayoutDirection = direction
      host.views[1]!.frame = CGRect(x: 760, y: 0, width: 440, height: 430)
      inner.frame = CGRect(x: 0, y: 0, width: 760, height: 430)
      host.take()
      guard let mirrored = host.hitTest(NSPoint(x: 760, y: 200)) as? MacDividers else {
        preconditionFailure("right-to-left page")
      }
      precondition(mirrored.accessibilityValue() as? CGFloat == 440)
      precondition(window.makeFirstResponder(mirrored))
      press(124)
      precondition(mirrored.accessibilityValue() as? CGFloat == 424, "right arrow shrinks the list")
      precondition(mirrored.accessibilityPerformIncrement())
      precondition(mirrored.accessibilityValue() as? CGFloat == 440, "increment widens the list")
      host.views[1]!.frame.origin.x = 0
      inner.frame.origin.x = 440
      host.take()
      let standard = host.hitTest(NSPoint(x: 440, y: 200)) as? MacDividers
      precondition(standard?.accessibilityValue() as? CGFloat == 440, "left-to-right page")
    }
  }
}
