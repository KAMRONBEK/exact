@MainActor private struct MailMaterials {
  private weak var button: NSView?
  private weak var bar: NSView?

  private func backdrop(
    _ name: String, _ host: SessionView, _ find: (String) -> UInt32?
  ) -> NSView? {
    guard let id = find(name), let backdrop = host.views[id]?.subviews.first,
      isAppBackdropSubview(backdrop)
    else { return nil }
    return backdrop.subviews.first
  }

  func checkHelp(
    _ host: SessionView, _ find: (String) -> UInt32?, open: Bool, deferred: Bool = false
  ) {
    guard #available(macOS 26.0, *) else { return }
    let box = host.views[find("shortcuts")!]!
    precondition(box.isHidden == !open)
    let effect = backdrop("shortcuts", host, find)
    if deferred {
      precondition(effect == nil, "built help glass before the first rows")
      return
    }
    guard let glass = effect as? NSGlassEffectView else { fatalError("missing help glass") }
    precondition(glass.bounds.size == box.bounds.size)
    precondition(glass.cornerRadius == 18 && glass.style == .regular && glass.tintColor == nil)
  }

  mutating func check(
    _ mode: String, _ cycle: Int, _ host: SessionView, _ find: (String) -> UInt32?
  ) {
    if mode == "search" {
      let sidebar = backdrop("command-bar", host, find) as? NSVisualEffectView
      precondition(sidebar?.material == .sidebar)
      return
    }
    guard #available(macOS 26.0, *) else { return }
    guard let face = backdrop("commands", host, find) as? NSGlassEffectView,
      let panel = backdrop("command-bar", host, find) as? NSGlassEffectView
    else { fatalError("missing command glass") }
    if cycle == 0 {
      button = face
      bar = panel
    } else {
      guard button === face, bar === panel else { fatalError("rebuilt command glass") }
    }
    precondition(face.style == .clear && face.tintColor == NSColor.controlAccentColor)
    precondition(panel.style == .regular && panel.cornerRadius == 14 && panel.tintColor == nil)
    for effect in [face, panel] {
      guard let wrapper = effect.superview, let owner = wrapper.superview else {
        fatalError("unmounted glass")
      }
      precondition(wrapper.frame == owner.bounds && effect.frame == wrapper.bounds)
      precondition(wrapper.hitTest(.zero) == nil)
      let ownerClip = owner.clipsToBounds
      let previous = wrapper.clipsToBounds
      var capture = MacMaterialCapture()
      capture.prepare(owner)
      capture.prepare(wrapper)
      precondition(wrapper.clipsToBounds && owner.clipsToBounds == ownerClip)
      capture.restore()
      precondition(wrapper.clipsToBounds == previous)
    }
    #if compiler(>=6.4)
      if #available(macOS 27.0, *) {
        precondition(face.effectIsInteractive && !panel.effectIsInteractive)
      }
    #endif
  }

  func dismissed(_ host: SessionView, _ find: (String) -> UInt32?) {
    precondition(backdrop("commands", host, find) == nil, "a closed command retained its glass")
    precondition(find("command-bar") == nil && find("query") == nil)
    for effect in [button, bar].compactMap({ $0 }) {
      precondition(effect.window == nil && effect.superview?.superview == nil)
    }
    // A later owner can request different geometry and interaction.
    guard #available(macOS 26.0, *), let panel = bar as? NSGlassEffectView else { return }
    panel.superview?.frame = NSRect(x: 0, y: 0, width: 32, height: 16)
    panel.cornerRadius = 2
    #if compiler(>=6.4)
      if #available(macOS 27.0, *) { panel.effectIsInteractive = true }
    #endif
  }
}

@MainActor private func checkMailLabels(
  _ host: SessionView, _ find: (String) -> UInt32?, selected: Bool
) {
  guard macCoreOffMain else { return }
  func labelImage(_ row: Int, _ column: Int) -> AnyObject {
    let child = host.snapshot!.children(find("thread-\(row)")!)[column]
    let label = host.views[child] as! SceneTextView
    label.updateLayer()
    return label.layer!.contents! as AnyObject
  }
  if selected {
    precondition(labelImage(0, 0) !== labelImage(1, 0), "stale checkmark")
  } else {
    precondition(labelImage(0, 0) === labelImage(1, 0), "duplicate checkbox bitmap")
    precondition(labelImage(1, 2) === labelImage(11, 2), "duplicate sender bitmap")
    precondition(labelImage(1, 2) !== labelImage(6, 2), "different weights shared a bitmap")
    precondition(labelImage(1, 2) !== labelImage(2, 2), "different senders shared a bitmap")
  }
}

@MainActor private func mailHeader(_ host: SessionView) -> () -> Void {
  func bounds(_ name: String) -> NSRect {
    guard let id = host.testIds.first(where: { $0.value == name })?.key,
      let view = host.views[id], let window = host.window
    else { fatalError("missing header item \(name)") }
    let frame = host.convert(view.bounds, from: view)
    guard host.bounds.contains(frame), frame.maxX <= window.minSize.width else {
      fatalError("\(name) outside minimum window at \(frame)")
    }
    if let text = view as? SceneTextView {
      guard let label = text.label else { fatalError("missing label for \(name)") }
      let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: label.text, attributes: [.font: label.font]))
      let width = CTLineGetTypographicBounds(line, nil, nil, nil)
      guard width <= frame.width + 1 / window.backingScaleFactor else {
        fatalError("\(label.text) needs \(width) at \(frame)")
      }
    }
    return frame
  }
  let frames = ["commands", "cursor", "count", "checked", "done", "mode", "help"].map {
    ($0, bounds($0))
  }
  return {
    for (name, original) in frames {
      let current = bounds(name)
      guard current == original else {
        fatalError("mail header \(name) moved from \(original) to \(current)")
      }
    }
  }
}

@MainActor private func checkMailArchive(
  _ host: SessionView, _ find: (String) -> UInt32?,
  _ key: (String, UInt16, (String, String)) -> Void
) -> [Double] {
  let checkHeader = mailHeader(host)
  func check(_ first: Int, selected: Int = 0) {
    checkHeader()
    for (name, value) in [
      ("cursor", "Thread \(first)"), ("count", "\(200 - first) loaded"),
      ("checked", "\(selected) selected"),
    ] {
      let actual = host.snapshot!.text(find(name)!)
      precondition(actual == value, "\(name) is \(actual), expected \(value)")
    }
    precondition(find("thread-\(first)") != nil)
    for removed in 0..<first {
      precondition(find("thread-\(removed)") == nil, "archived message returned")
    }
  }
  let rows = (1...12).map { host.views[find("thread-\($0)")!] as! SceneBoxView }
  let origins = rows.map { $0.frame.minY }
  var writes = [Int](repeating: 0, count: rows.count)
  let observations = rows.enumerated().map { i, row in
    row.observe(\.needsDisplay, options: .new) { _, change in
      if change.newValue == true { writes[i] += 1 }
    }
  }
  withExtendedLifetime(observations) {
    for undo in [false, true] {
      writes = [Int](repeating: 0, count: rows.count)
      key(undo ? "z" : "e", undo ? 6 : 14, ("done", undo ? "0 done" : "1 done"))
      check(undo ? 0 : 1)
      for (i, row) in rows.enumerated() {
        precondition(host.views[find("thread-\(i + 1)")!] === row)
        precondition(row.frame.minY == origins[i] - (undo ? 0 : 36))
      }
      guard writes[0] > 0, writes.dropFirst().allSatisfy({ $0 == 0 }) else {
        fatalError("repaint requests for selection and moved rows on undo=\(undo): \(writes)")
      }
    }
  }
  var samples: [Double] = []
  for first in 1...24 {
    let start = DispatchTime.now().uptimeNanoseconds
    key("e", 14, ("done", "\(first) done"))
    samples.append(Double(DispatchTime.now().uptimeNanoseconds - start) / 1e6)
    check(first)
  }
  key("z", 6, ("done", "23 done"))
  check(23)
  key("x", 7, ("checked", "1 selected"))
  key("e", 14, ("done", "24 done"))
  check(24)
  key("z", 6, ("done", "23 done"))
  check(23, selected: 1)
  for first in 24...198 {
    key("e", 14, ("done", "\(first) done"))
    check(first)
  }
  key("j", 38, ("cursor", "Thread 199"))
  key("e", 14, ("done", "199 done"))
  precondition(find("thread-199") == nil && find("thread-198") != nil)
  precondition(host.snapshot!.text(find("cursor")!) == "Thread 198")
  key("z", 6, ("done", "198 done"))
  precondition(host.snapshot!.text(find("cursor")!) == "Thread 199")
  key("k", 40, ("cursor", "Thread 198"))
  key("e", 14, ("done", "199 done"))
  check(199)
  key("e", 14, ("done", "200 done"))
  precondition(find("thread-199") == nil && host.snapshot!.text(find("count")!) == "0 loaded")
  checkHeader()
  key("z", 6, ("done", "199 done"))
  check(199)
  return samples
}

@MainActor private func checkAvatarReuse(_ host: SessionView, _ scroll: () -> Void) {
  guard host.rowRecycleAllowed else {
    scroll()
    return
  }
  let avatars = host.testIds.compactMap { key, name -> SceneImageView? in
    guard name.hasPrefix("avatar-"), let view = host.views[key] as? SceneImageView,
      view.currentImage != nil
    else { return nil }
    return view
  }
  let previous = avatars.map { $0.incarnation }
  var writes = 0
  let observers = avatars.map { view in
    view.layer!.sublayers!.first!.observe(\.contents) { _, _ in writes += 1 }
  }
  withExtendedLifetime(observers) { scroll() }
  let reused = zip(avatars, previous).filter {
    $0.incarnation != $1 && host.views[$0.nodeId] === $0
  }
  guard !reused.isEmpty && writes == 0 else {
    fatalError("\(writes) bitmap writes for \(reused.count) reused avatars of \(avatars.count)")
  }
}

@MainActor private func ownedTrackingAreas(_ view: NSView) -> Int {
  let own = view.trackingAreas.filter {
    $0.owner is SessionView || $0.owner is SceneBoxView || $0.owner is SceneTextView
  }.count
  return own + view.subviews.reduce(0) { $0 + ownedTrackingAreas($1) }
}
