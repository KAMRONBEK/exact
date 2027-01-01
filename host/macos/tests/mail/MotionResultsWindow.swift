extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func spin(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }
    func press(_ name: String) {
      guard let id = find(name), host.performAccessiblePress(id) else {
        fatalError("press \(name)")
      }
    }
    func layers(_ name: String) -> [CALayer] {
      let layer = host.views[find(name)!]!.layer!
      return [layer] + (layer.sublayers ?? [])
    }
    func tracks(_ name: String) -> [String] {
      if name == "gone" {
        return layers("parent").compactMap { $0.name == "exact.exit" ? "ghost" : nil }
      }
      return layers(name).flatMap { $0.animationKeys() ?? [] }
        .filter { $0.hasPrefix("exact") && !$0.contains(".fill") }
    }
    // Core Animation discards the tracks of a window that is not on the screen.
    window.alphaValue = 0
    window.orderFrontRegardless()
    spin(0.5)
    func until(_ message: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(4)
      while !ready() {
        if Date() >= limit { fatalError(message) }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
    }
    func departing() -> CALayer? {
      layers("holder").first { $0.name == "exact.exit" && $0.bounds.width >= 70 }
    }
    var failures = [String]()
    func check(_ ok: Bool, _ message: String) {
      if !ok {
        failures.append(message)
      }
    }
    // The layer clock freezes each sample while Core Animation builds the presentation.
    func sampleFill(dark: Bool, reduced: Bool, overshoot: Bool = false) {
      let layer = CALayer()
      layer.bounds = CGRect(x: 0, y: 0, width: 10, height: 10)
      layer.speed = 0
      host.layer!.addSublayer(layer)
      defer { layer.removeFromSuperlayer() }
      func stop(_ offset: Float, _ pair: (UInt32, UInt32)) -> MotionStopSpec {
        MotionStopSpec(
          offset: offset, easing: nil, opacity: nil, translate: nil,
          scale: nil, rotate: nil, background: pair)
      }
      let spec = MotionAnimSpec(
        name: "paint", durationMs: 1000, delayMs: 0,
        iterations: 1, infinite: false, paused: false, direction: 0, fillMode: 3,
        easing: overshoot ? .cubicBezier(0.3, -1, 0.7, 2) : .linear,
        transforms: [], transformStops: 0,
        stops: [
          stop(0, (0, overshoot ? 0xff00_0004 : 0xff00_0040)), stop(1, (0xff00_00ff, 0x0000_ffff)),
        ])
      var basis = MacFades.Basis(
        reduced: reduced, opacity: 1, w: 0.1, h: 0.1,
        angle: 0, x: 0, y: 0, scale: 1)
      basis.dark = dark
      host.fades.play([spec], layer, basis, 1, clocks: [(1, nil)])
      for fraction in overshoot ? [0.32] : [0.25, 0.5, 0.75] {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.timeOffset = 1 + fraction
        CATransaction.commit()
        CATransaction.flush()
        if overshoot {
          let color = NSColor(cgColor: layer.presentation()!.backgroundColor!)!.usingColorSpace(
            .sRGB)!
          let blue = color.blueComponent * 255
          check(abs(blue - 155) <= 1, "overshoot blue channel was \(blue)")
          continue
        }
        let progress = reduced ? 1 : fraction
        let alpha = progress + (dark ? 64.0 / 255 * (1 - progress) : 0)
        guard let fill = layer.presentation()?.backgroundColor,
          let color = NSColor(cgColor: fill)?.usingColorSpace(.sRGB),
          abs(color.alphaComponent - alpha) < 0.01,
          abs(color.blueComponent - (dark ? progress / alpha : 0)) < 0.01,
          abs(color.redComponent - (dark ? 1 - progress / alpha : 1)) < 0.01
        else {
          fatalError(
            "wrong fill at \(fraction), dark \(dark), reduced \(reduced): \(String(describing: layer.presentation()?.backgroundColor))"
          )
        }
      }
    }
    sampleFill(dark: false, reduced: false)
    sampleFill(dark: true, reduced: false)
    sampleFill(dark: true, reduced: true)
    sampleFill(dark: true, reduced: false, overshoot: true)
    func track(_ layer: CALayer?) -> CAKeyframeAnimation? {
      guard let layer,
        let key = layer.animationKeys()?.first(where: { $0.hasPrefix("exact.keyframe") })
      else { return nil }
      return layer.animation(forKey: key) as? CAKeyframeAnimation
    }
    let plain = host.views[find("plain")!] as! SceneBoxView
    check(plain.fillLayer == nil, "opacity allocated a fill")
    for name in ["tap", "hit"] {
      let label = (host.views[find(name)!] as! SceneLinkTextView).textView
      check(track(macShadowBackground(label) ?? label.layer) != nil, "missing \(name) fill")
    }
    let clip = host.views[find("clip")!] as! SceneBoxView
    check(track(clip.layer) != nil && clip.layer?.cornerRadius == 5, "missing clipped fill")
    let shape = host.views[find("shape")!] as! SceneBoxView
    let target = shape.fillLayer as? CAShapeLayer
    check(target?.path != nil && track(target) != nil, "missing transparent shape track")
    let outlined = host.views[find("outlined")!] as! SceneBoxView
    let originalFill = outlined.fillLayer
    let flipped = originalFill!.contentsAreFlipped()
    let width = outlined.frame.width
    outlined.frame.size.width += 1
    outlined.invalidateLayer()
    outlined.updateLayer()
    check(
      outlined.fillLayer === originalFill && track(originalFill) != nil, "resize lost shape track")
    outlined.frame.size.width = 0
    check(outlined.bounds.width == 0, "box did not collapse")
    outlined.updateLayer()
    outlined.frame.size.width = width
    outlined.updateLayer()
    check(
      outlined.fillLayer === originalFill && track(outlined.fillLayer) != nil, "collapse lost track"
    )
    let ink = host.views[find("ink")!]!
    check(track(macShadowBackground(ink)) != nil, "shadow covers track")
    let id = find("scheme")!
    let box = host.views[id] as! SceneBoxView
    let initial = track(box.fillLayer ?? box.layer)
    let dark = !macViewIsDark(box)
    let appearance = window.appearance
    window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
    window.displayIfNeeded()
    let rounded = box.fillLayer ?? box.layer!
    check(rounded.cornerRadius == 4, "lost uniform radius")
    let updated = track(rounded)
    check(updated?.beginTime == initial?.beginTime && updated != nil, "scheme reset clock")
    check(
      (updated?.values as? [CGColor])?.first == packedCGColor(dark ? 0x0000_ffff : 0xff00_00ff),
      "stale scheme")
    window.appearance = appearance
    let original = find("tip")!
    press("toggle")
    until("Tooltip did not fade") {
      guard let opacity = departing()?.presentation()?.opacity else { return false }
      return opacity < 0.65
    }
    var finished: Bool?
    MotionResults.of(host).groups[original]?.follow {
      finished = $0
      return true
    }
    let turn = departing()!.presentation()!.opacity
    func picture(_ width: CGFloat) -> CALayer {
      let ghosts = layers("holder").filter { $0.name == "exact.exit" }
      guard let picture = ghosts.first(where: { $0.bounds.width == width })?.presentation()
      else { fatalError("missing \(width) in \(ghosts.map { $0.bounds.width })") }
      return picture
    }
    func blue(_ layer: CALayer) -> CGFloat {
      guard let fill = (layer as? CAShapeLayer)?.fillColor ?? layer.backgroundColor,
        let color = NSColor(cgColor: fill)?.usingColorSpace(.sRGB)
      else { fatalError("missing animated fill") }
      return color.blueComponent
    }
    let shaped = picture(40)
    check(shaped.mask == nil && shaped.sublayers?.first is CAShapeLayer, "masked whole picture")
    check(shaped.sublayers?.first?.contentsAreFlipped() == flipped, "flipped exit path")
    let pictures = [34, 35, 36].map { picture(CGFloat($0)) }
    func checkCorners() {
      for ghost in pictures {
        let width = ghost.bounds.width
        let image = (ghost.contents ?? ghost.sublayers?.last?.contents) as! CGImage
        let pixels = NSBitmapImageRep(cgImage: image)
        check(
          pixels.colorAt(x: width == 34 ? 0 : pixels.pixelsWide - 1, y: 0)?.alphaComponent == 0,
          "opaque corner at \(width)")
      }
    }
    let outlineLevel = blue(shaped.sublayers?.first ?? shaped)
    check(abs(outlineLevel - CGFloat(1 - turn)) < 0.04, "outline lost its fill clock")
    let shadow = picture(41)
    check(blue(shadow) > 0, "missing shadow exit")
    if let image = shadow.contents {
      check(
        NSBitmapImageRep(cgImage: image as! CGImage).colorAt(x: 39, y: 1)?.alphaComponent == 0,
        "shadow baked fill")
    }
    let tint = picture(43)
    let level = blue(tint)
    check(abs(level - CGFloat(1 - turn)) < 0.04, "exit clock \(level) vs \(1-turn)")
    guard let contents = tint.contents else { fatalError("missing exit picture") }
    check(
      NSBitmapImageRep(cgImage: contents as! CGImage).colorAt(x: 2, y: 2)?.alphaComponent == 0,
      "exit baked its fill")
    let slide = picture(65).affineTransform()
    let fade = picture(61).opacity
    let pair = picture(62).affineTransform()
    let short = picture(64).affineTransform()
    let back = picture(66).affineTransform()
    let moving = picture(48).affineTransform().tx
    let offset = picture(46).opacity
    let waiting = picture(59).opacity
    func presented(_ name: String) -> CALayer { layers(name)[0].presentation()! }
    let returned = CACurrentMediaTime()
    press("toggle")
    until("Tooltip did not return") { find("tip") != nil }
    guard departing() == nil else { fatalError("two copies of Tooltip") }
    let tip = layers("tip")[0]
    until("missing Tooltip layer") { tip.superlayer != nil && tip.presentation() != nil }
    let first = tip.presentation()!.opacity
    guard abs(first - turn) < 0.1 else { fatalError("Tooltip jumped from \(turn) to \(first)") }
    let color = blue(presented("tint"))
    check(abs(color - level) < 0.05, "fill jumped from \(level) to \(color)")
    let returnedBox = host.views[find("outlined")!] as! SceneBoxView
    check(abs(blue(returnedBox.fillLayer!.presentation()!) - outlineLevel) < 0.05, "outline jumped")
    let resumed = layers("slide")[0].presentation()!.affineTransform()
    let enter = layers("enter")[0]
    let alpha = enter.presentation()!.opacity
    guard slide.tx > 10, slide.a < 0.9, abs(slide.tx - resumed.tx) < 4,
      abs(slide.a - resumed.a) < 0.04, abs(alpha - fade) < 0.06
    else { fatalError("return \(slide) -> \(resumed), opacity \(fade) -> \(alpha)") }
    let resumedX = presented("moving").affineTransform().tx
    check(abs(moving - resumedX) < 5, "translation \(moving) -> \(resumedX)")
    let early = presented("offset").opacity
    check(abs(offset - early) < 0.08, "negative delay \(offset) -> \(early)")
    let axes = presented("pair").affineTransform()
    check(abs(axes.a - pair.a) < 0.05 && abs(axes.d - pair.d) < 0.05, "scale \(pair) -> \(axes)")
    let angle = presented("short").affineTransform().b
    check(abs(angle - short.b) < 0.1, "finished rotation \(short.b) -> \(angle)")
    for name in ["clock", "source", "driven"] {
      let value = presented(name).opacity
      check(abs(value - turn) < 0.08, "\(name) faded from \(turn) to \(value)")
    }
    let held = presented("wait").opacity
    check(abs(held - waiting) < 0.06, "steps \(waiting) -> \(held)")
    press("widen")
    until("Tooltip did not resize") { tip.bounds.width == 90 }
    until("return did not advance") { (tip.presentation()?.opacity ?? 0) > first + 0.06 }
    let other = presented("other").opacity
    check(abs(other - tip.presentation()!.opacity) < 0.06, "unrelated rotation opacity \(other)")
    check(presented("early").opacity > offset + 0.05, "active entrance lost")
    let shifted = presented("back").affineTransform().tx
    check(abs(shifted - back.tx) < 4, "resized entrance \(back.tx) -> \(shifted)")
    let mixed = presented("mixed").affineTransform().tx
    check(mixed > 5, "resized return \(mixed)")
    let dynamic = layers("dynamic")[0]
    guard dynamic.animation(forKey: "exact.keyframe.return.opacity") != nil else {
      fatalError("removing the exit cut off the return")
    }
    let changingID = find("changing")!
    let changing = host.views[changingID] as! SceneBoxView
    let removed: ExactSceneKeyframeAnim? = host.snapshot!.row(changingID, .keyframeanim)
    check(removed == nil, "exit row still present")
    let toDark = !macViewIsDark(changing)
    changing.appearance = NSAppearance(named: toDark ? .darkAqua : .aqua)
    host.refreshAppearances(in: [changingID])
    let end = (track(changing.fillLayer ?? changing.layer)?.values as? [CGColor])?.last
    check(end == packedCGColor(toDark ? 0x0000_ffff : 0xff00_00ff), "stale return destination")
    returnedBox.paint = nil
    returnedBox.invalidateLayer()
    host.fades.apply(host, host.snapshot!, [find("outlined")!])
    check(track(returnedBox.layer) != nil, "removing paint lost the track")
    let resized = tip.presentation()!.opacity
    let stepped = layers("stairs")[0].presentation()?.opacity
    let discrete = layers("discrete")[0].presentation()?.opacity
    guard resized < 0.9, stepped == discrete, stepped != nil else {
      fatalError(
        "resize \(resized), steps \(String(describing: stepped)), discrete \(String(describing: discrete))"
      )
    }
    until("delayed entrance did not advance") {
      (enter.presentation()?.opacity ?? 0) >= fade + (1 - fade) / 2
    }
    let half = CACurrentMediaTime() - returned
    check(abs(half - 0.3) < 0.12, "entrance halfway at \(half)")
    until("Tooltip stayed faded") { tip.presentation()?.opacity == 1 }
    check(
      abs(blue(presented("tint")) - level * (1 - CGFloat(CACurrentMediaTime() - returned) / 2))
        < 0.05, "return fill lost its clock")
    let duration = CACurrentMediaTime() - returned
    guard abs(duration - 2 * Double(1 - turn)) < 0.25 else {
      fatalError("Tooltip took \(duration) seconds to return from \(turn)")
    }
    for name in ["reverse", "paused"] {
      let value = presented(name).opacity
      check(value < 0.05, "\(name) entrance ended at \(value)")
    }
    checkCorners()
    let stretch = presented("list").affineTransform().d
    press("toggle")
    until("second exit did not start") { (departing()?.presentation()?.opacity ?? 1) < 0.55 }
    let captured = picture(49).affineTransform().d
    check(abs(stretch - captured) < 0.06, "list \(stretch) -> \(captured)")
    press("toggle")
    until("second return did not start") { find("tip") != nil }
    let again = layers("tip")[0]
    until("second return did not advance") {
      guard again.superlayer != nil, let value = again.presentation()?.opacity else { return false }
      return value > 0.61 && value < 0.8
    }
    press("toggle")
    until("third exit did not start") { (departing()?.presentation()?.opacity ?? 1) < 0.59 }
    let beforeTurn = picture(63).affineTransform().b
    let last = CACurrentMediaTime()
    press("toggle")
    until("last return did not advance") {
      guard find("tip") != nil, let value = layers("tip")[0].presentation()?.opacity else {
        return false
      }
      return value > 0.72 && value < 0.9
    }
    let rotating = presented("tilt").affineTransform().b
    let shrinking = presented("uniform").affineTransform().a
    check(beforeTurn > 0.3 && rotating > 0.1, "rotation \(beforeTurn) -> \(rotating)")
    check(shrinking < 0.95, "uniform scale \(shrinking)")
    until("last return did not finish") {
      find("tip") != nil && layers("tip")[0].superlayer != nil
        && layers("tip")[0].presentation()?.opacity == 1
    }
    for name in ["pair", "tilt", "slide"] {
      let matrix = presented(name).affineTransform()
      check(abs(matrix.a - 1) < 0.04 && abs(matrix.b) < 0.04, "\(name) still moving \(matrix)")
    }
    if !failures.isEmpty {
      fputs(failures.joined(separator: ", ") + "\n", stderr)
      fatalError("motion checks failed")
    }
    let took = CACurrentMediaTime() - last
    guard took > 0.55, finished == false, text("log").isEmpty else {
      fatalError("repeat \(took), finished \(String(describing: finished)), log \(text("log"))")
    }
    func run(
      _ name: String, atLeast seconds: Double, older: String? = nil, _ during: () -> Void = {}
    ) {
      let before = text("log")
      let start = Date()
      press("go-\(name)")
      spin(0.15)
      let played = tracks(name)
      if played.isEmpty { fatalError("\(name) played nothing") }
      during()
      until("\(name) had no answer for \(played)") { text("log") != before }
      let took = Date().timeIntervalSince(start)
      let left = tracks(name)
      let ended = older.map { left.contains($0) } ?? left.isEmpty
      if took < seconds || !ended || text("log") != before + name {
        fatalError("\(name) answered \(text("log")) after \(took) with \(left) left")
      }
    }
    for name in ["scale", "turn", "steps", "fill", "round", "edge"] { run(name, atLeast: 0.3) }
    // The keyframes start again at the new width and keep their clock.
    run("swing", atLeast: 0.6) { press("widen") }
    run("spin", atLeast: 0.6) { press("resize") }
    run("repaint", atLeast: 0.6) { press("widen") }
    run("gone", atLeast: 0.6)
    // Neither the fill nor the turn that started with prime belongs to the next update.
    press("prime")
    // AppKit can coalesce two updates before it paints the first fill.
    until("prime did not start the fill") { tracks("fresh").contains("exact.backgroundColor") }
    run("fresh", atLeast: 0.3, older: "exact.backgroundColor")
    press("pause")
    run("resume", atLeast: 0.3)
    run("partial", atLeast: 0.3, older: "exact.rotate")
    // The system discards the playback after an update that leaves the card alone.
    run("fade", atLeast: 0.15) {
      press("tick")
      until("tick did not publish") { text("count") == "1" }
      for layer in layers("fade") { layer.removeAllAnimations() }
    }
    checkRepeatedEntries(host, find("repeat")!) { press("play-" + $0) }
  }
}
