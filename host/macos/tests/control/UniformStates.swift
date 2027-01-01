extension ExactMacAppDelegate {
  /// The renderer shows what a state changes, and the views over its drawing do not cover it.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    NSApp.finishLaunching()
    guard let host = sessionView else { fatalError("no window") }
    let deadline = Date().addingTimeInterval(30)
    func turn() { _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05)) }
    while host.testIds.count < 3, Date() < deadline { turn() }
    func view(_ name: String) -> NSView {
      host.views[host.testIds.first { $0.value == name }!.key]!
    }
    let named: [(String, [CGFloat])] = [
      ("black", [0, 0, 0]), ("white", [1, 1, 1]), ("red", [1, 0, 0]), ("green", [0, 1, 0]),
      ("blue", [0, 0, 1]),
    ]
    // The screen's profile moves a colour, so this gives the nearest of those that the page has.
    func pixel(_ x: Int, _ y: Int) -> NSColor {
      // A snapshot of the front window would follow the popover.
      host.layoutSubtreeIfNeeded()
      let image = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
      host.drawMacPicture(host, host.bounds, image, allowDefer: false) { _ in }
      let scale = image.pixelsWide / Int(host.bounds.width)
      return image.colorAt(x: x * scale, y: y * scale)!
    }
    func colour(_ x: Int, _ y: Int) -> String {
      let seen = pixel(x, y)
      let parts = [seen.redComponent, seen.greenComponent, seen.blueComponent]
      func away(_ from: [CGFloat]) -> CGFloat {
        zip(from, parts).map { ($0 - $1) * ($0 - $1) }.reduce(0, +)
      }
      return named.min { away($0.1) < away($1.1) }!.0
    }
    // The key's ground and its black letter, and what is in the box that comes.
    func shows(_ what: String, _ ground: String, _ box: String) {
      let wanted = [ground, "black", box]
      func shown() -> [String] { [colour(10, 40), colour(50, 40), colour(50, 150)] }
      while shown() != wanted, Date() < deadline { turn() }
      if shown() != wanted { fatalError("\(what): \(shown()), not \(wanted)") }
    }
    while colour(220, 20) != "green", Date() < deadline { turn() }
    if colour(220, 20) != "green" { fatalError("\(colour(220, 20)) stands in for a picture") }
    let late = host.snapshot!.sideText((view("late") as! SceneImageView).nodeId, .imagesource)
    URLSession.shared.dataTask(with: URL(string: late + "?go")!).resume()
    // Red comes over green, and the display's profile keeps some green in red.
    comes("a late picture", 220, 20) { ($0.greenComponent - 0.25) / 0.75 }
    let key = view("key") as! SceneControlView
    shows("at rest", "white", "white")
    for (scheme, wanted) in [(2, "green"), (1, "blue")] as [(UInt32, String)] {
      host.applyWindowScheme(scheme)
      while colour(170, 20) != wanted, Date() < deadline { turn() }
      if colour(170, 20) != wanted { fatalError("scheme \(scheme) shows \(colour(170, 20))") }
    }
    host.updateHover(key)
    shows("under the pointer", "blue", "white")
    // The layer of the key's view, which the host scales, holds the key's drawing.
    func isLifted(_ view: NSView) -> Bool {
      view.layer?.sublayers?.contains { $0.zPosition == uniformDepth } == true
    }
    if isLifted(key) { fatalError("the key is apart before a press") }
    host.press.hold(key, true, host)
    shows("pressed", "red", "white")
    if !isLifted(key) { fatalError("the key's drawing does not follow its view") }
    if key.layer?.animation(forKey: "exact.press.background") != nil {
      fatalError("the view covers the letter")
    }
    host.press.hold(key, false, host)
    shows("let go", "blue", "white")
    host.updateHover(view("shy"))
    shows("beside it", "white", "green")
    func comes(_ what: String, _ x: Int, _ y: Int, _ part: (NSColor) -> CGFloat) {
      var ways: [CGFloat] = []
      let deadline = Date().addingTimeInterval(8)
      while ways.last ?? 1 > 0.2, Date() < deadline {
        turn()
        ways.append(part(pixel(x, y)))
      }
      guard ways.contains(where: { (0.3..<0.75).contains($0) }), ways.last! <= 0.2 else {
        fatalError("\(what) went by \(ways)")
      }
    }
    host.updateHover(view("slow"))
    comes("a colour with a transition", 170, 70) { $0.redComponent }
    host.updateHover(nil)
    shows("at rest again", "white", "white")
    while isLifted(key), Date() < deadline { turn() }
    if isLifted(key) { fatalError("the key stayed apart") }
    let window = host.window!
    if !window.isKeyWindow { window.becomeKey() }
    precondition(window.makeFirstResponder(host))
    window.selectKeyView(following: host)
    precondition(window.firstResponder === key)
    // A scaled part has opaque ink. Its view supplies the opacity.
    while colour(10, 40) != "black", Date() < deadline { turn() }
    let fade = key.layer?.animation(forKey: "exact.hover.opacity") as? CABasicAnimation
    guard isLifted(key), colour(10, 40) == "black", fade?.toValue as? Float == 0.5 else {
      fatalError("the scaled key needs an opaque tile and a half-opacity view")
    }

    // A box that stays on the page must match the half-opacity box below it.
    let tile = view("tile") as! SceneBoxView
    window.selectKeyView(following: key)
    precondition(window.firstResponder === tile)
    let reference = pixel(50, 260)
    while pixel(50, 220) != reference, Date() < deadline { turn() }
    guard !isLifted(tile), reference.redComponent < 0.9, pixel(50, 220) == reference else {
      fatalError("the page did not draw the tile at half opacity")
    }
    window.alphaValue = 0
    window.makeKeyAndOrderFront(nil)
    let dialogs = MacDialogHost(background: false)
    dialogs.host = host
    host.dialogHostStorage = dialogs
    precondition(host.performAccessiblePress((view("open") as! SceneBoxView).nodeId))
    while macInputWindow(host) === window, Date() < deadline { turn() }
    precondition(macInputWindow(host) !== window)
    precondition(window.makeFirstResponder(key))
    window.selectKeyView(following: key)
    precondition(window.firstResponder === tile)
    while pixel(50, 220) != reference, Date() < deadline { turn() }
    precondition(pixel(50, 220) == reference)
    precondition(host.performAccessiblePress((view("mute") as! SceneBoxView).nodeId))
    while !tile.isInert || pixel(50, 220).redComponent < 0.95 {
      if Date() >= deadline { fatalError("inert tile beside a popover kept its focus colour") }
      turn()
    }

    // A reader finds the words of a button once, as its name.
    let button = view("open") as! SceneBoxView
    _ = host.accessibilityChildren()
    let children = button.accessibilityChildren() ?? []
    guard button.accessibilityLabel() == "Panel", children.isEmpty else {
      let name = button.accessibilityLabel() ?? "no name"
      fatalError("a reader finds \(name), and in it \(children)")
    }
    // The press took a box from the page. While it leaves it shows what was drawn of it.
    func find(in layer: CALayer) -> CALayer? {
      layer.name == "exact.exit" ? layer : layer.sublayers?.lazy.compactMap(find).first
    }
    guard let contents = find(in: host.layer!)?.contents else { fatalError("nothing leaves") }
    let left = NSBitmapImageRep(cgImage: contents as! CGImage)
    let inks = [0.25, 0.75].map { part in
      left.colorAt(x: left.pixelsWide / 2, y: Int(CGFloat(left.pixelsHigh) * part))!
    }
    guard inks[0].blueComponent > 0.8, inks[0].alphaComponent == 1, inks[1].greenComponent > 0.8
    else { fatalError("what leaves shows \(inks)") }
  }
}
