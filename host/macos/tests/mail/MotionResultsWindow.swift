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
      layers("holder").first { $0.name == "exact.exit" && $0.bounds.width == width }!
        .presentation()!
    }
    let slide = picture(65).affineTransform()
    let fade = picture(61).opacity
    let pair = picture(62).affineTransform()
    let short = picture(64).affineTransform()
    let back = picture(66).affineTransform()
    let moving = picture(48).affineTransform().tx
    let offset = picture(46).opacity
    let waiting = picture(59).opacity
    var failures = [String]()
    func check(_ ok: Bool, _ message: String) {
      if !ok { failures.append(message) }
    }
    func presented(_ name: String) -> CALayer { layers(name)[0].presentation()! }
    let returned = CACurrentMediaTime()
    press("toggle")
    until("Tooltip did not return") { find("tip") != nil }
    guard departing() == nil else { fatalError("two copies of Tooltip") }
    let tip = layers("tip")[0]
    until("missing Tooltip layer") { tip.superlayer != nil && tip.presentation() != nil }
    let first = tip.presentation()!.opacity
    guard abs(first - turn) < 0.1 else { fatalError("Tooltip jumped from \(turn) to \(first)") }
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
    let duration = CACurrentMediaTime() - returned
    guard abs(duration - 2 * Double(1 - turn)) < 0.25 else {
      fatalError("Tooltip took \(duration) seconds to return from \(turn)")
    }
    for name in ["reverse", "paused"] {
      let value = presented(name).opacity
      check(value < 0.05, "\(name) entrance ended at \(value)")
    }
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
    if !failures.isEmpty { fatalError(failures.joined(separator: ", ")) }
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
  }
}
