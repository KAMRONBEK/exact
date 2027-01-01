private final class BorderWindow: NSWindow {
  var scale: CGFloat = 1
  override var backingScaleFactor: CGFloat { scale }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let host = sessionView!
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func wait(_ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        precondition(Date() < deadline, "border update timed out")
        RunLoop.main.run(mode: .default, before: deadline)
      }
      window!.layoutIfNeeded()
      window!.displayIfNeeded()
    }
    wait { id("next") != nil }
    func edges(_ name: String) -> [Int] {
      let view = host.views[id(name)!]!
      let box =
        (view as? SceneLinkTextView)?.textView ?? (view as? SceneBoxView)?.paintSurface ?? view
      box.displayIfNeeded()
      let layer = box.layer!
      let (w, h) = (Int(layer.bounds.width), Int(layer.bounds.height))
      let ctx = CGContext(
        data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w,
        space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
      ctx.setFillColor(gray: 1, alpha: 1)
      ctx.fill(layer.bounds)
      layer.render(in: ctx)
      let pixels = ctx.data!.assumingMemoryBound(to: UInt8.self)
      func changes(_ count: Int, _ index: (Int) -> Int) -> Int {
        guard count > 28 else { return 0 }
        var runs = 0
        for i in 15..<(count - 14) {
          if (pixels[index(i)] < 128) != (pixels[index(i - 1)] < 128) { runs += 1 }
        }
        return runs
      }
      // The bitmap starts at the bottom of the flipped view.
      let result = [
        changes(w) { $0 + w * (h - 2) }, changes(w) { $0 + w },
        changes(h) { $0 * w + 1 }, changes(h) { $0 * w + w - 2 },
      ]
      if ["ring", "seed"].contains(name) {
        // A rounded corner leaves the tip empty and carries ink through the arc.
        precondition(pixels[0] > 240)
        precondition((2..<10).contains { y in (2..<10).contains { x in pixels[y * w + x] < 128 } })
        if result == [0, 0, 0, 0] {
          precondition(pixels[w + w / 2] < 128)
        }
      }
      NSLog("border transitions %@ %dx%d %@", name, w, h, result.description)
      return result
    }
    func dashed(_ counts: [Int]) -> Bool {
      counts[0] > 40 && counts[1] > 40 && counts[2] >= 4 && counts[3] >= 4
    }
    let seed = edges("seed")
    let first = edges("ring")
    func divider() -> Int {
      let counts = edges("line")
      precondition(counts[0] == 0 && counts[1] > 40)
      return counts[1]
    }
    let line = divider()
    precondition(seed == [0, 0, 0, 0] && dashed(first))
    precondition(dashed(edges("link")))
    let label = host.views[id("label")!]!
    precondition(edges("label") == seed)
    let background = label.layer!.backgroundColor!
    let scene = host.snapshot!
    let probe = BorderWindow(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 80),
      styleMask: .borderless, backing: .buffered, defer: false)
    let row = SceneBoxView(nodeId: 0, frame: NSRect(x: 0, y: 0, width: 304, height: 64))
    probe.contentView!.addSubview(row)
    let ring = id("ring")!
    row.paint = scene.row(id("seed")!, .paint)
    row.updateLayer()
    precondition(row.fillLayer?.borderWidth == 2)
    row.setFrameSize(NSSize(width: 380, height: 64))
    configureBorderPattern(row, scene, ring)
    row.paint = scene.row(ring, .paint)
    row.displayIfNeeded()
    precondition(row.layer!.sublayers?.first?.contentsScale == 1)
    probe.scale = 2
    row.viewDidChangeBackingProperties()
    if row.needsDisplay { row.updateLayer() }
    let sides = row.layer!.sublayers!.compactMap { $0 as? CAShapeLayer }
    let scaled =
      sides.count == 4
      && sides.allSatisfy { edge in
        let stroke = edge.sublayers?.first
        return edge.contentsScale == 2 && edge.mask?.contentsScale == 2
          && stroke?.contentsScale == 2 && stroke?.mask?.contentsScale == 2
      }
    precondition(scaled)
    let solid = SceneBoxView(nodeId: 1, frame: row.frame)
    probe.contentView!.addSubview(solid)
    solid.paint = scene.row(id("seed")!, .paint)
    solid.paint?.top_light = 0xff00_00ff
    solid.paint?.top_dark = 0xff00_00ff
    solid.updateLayer()
    let wedges = solid.layer!.sublayers!.compactMap { $0 as? CAShapeLayer }
    precondition(wedges.count == 4 && wedges.allSatisfy { $0.mask?.contentsScale == 2 })
    probe.scale = 1
    solid.viewDidChangeBackingProperties()
    precondition(wedges.allSatisfy { $0.contentsScale == 1 && $0.mask?.contentsScale == 1 })
    func advance() {
      func style() -> UInt32 {
        let row: ExactSceneBorderPattern? = host.snapshot?.row(ring, .borderpattern)
        return row?.patterns ?? 0
      }
      let before = style()
      precondition(host.performAccessiblePress(id("next")!))
      wait { style() != before }
    }
    advance()
    let dots = edges("ring")
    precondition(zip(dots, first).allSatisfy { $0 > $1 * 2 })
    precondition(divider() > line + 10)
    precondition(dashed(edges("label")) && label.layer!.backgroundColor == background)
    advance()
    precondition(edges("ring") == seed && edges("label") == seed)
    precondition(label.layer!.backgroundColor == background)
  }
}
